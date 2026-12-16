"""Compare matched outcome estimators with and without future state prediction."""

import argparse, copy, gzip, json
from pathlib import Path
import torch
from torch import nn
from torch.nn import functional as F
from jepa_policy import STATE, OPTION, LATENT, Examples
from jepa_features import BASE, restore, digest


def outcomes():
    result = {}
    for prefix, count in (("teacher", 192), ("bridge", 24)):
        for i in range(count):
            with gzip.open(f"{prefix}/{i:04}.json.gz") as f:
                for g in json.load(f):
                    if g["error"]:
                        continue
                    if g["seed"] in result:
                        raise ValueError("duplicate deal")
                    result[g["seed"]] = [
                        g["winner"],
                        g["end"]["turn"],
                        g["end"]["life"],
                    ]
    return result


class Critic(nn.Module):
    def __init__(self):
        super().__init__()
        self.enc = nn.Sequential(
            nn.Linear(STATE, 96),
            nn.LayerNorm(96),
            nn.SiLU(),
            nn.Linear(96, 64),
            nn.LayerNorm(64),
        )
        self.a = nn.Sequential(nn.Linear(OPTION + 64, 64), nn.LayerNorm(64), nn.SiLU())
        self.state = nn.Sequential(nn.Linear(64, 96), nn.SiLU(), nn.Linear(96, 64))
        self.dynamics = nn.Sequential(nn.Linear(128, 96), nn.SiLU(), nn.Linear(96, 64))
        self.head = nn.Sequential(nn.Linear(128, 32), nn.SiLU(), nn.Linear(32, 1))

    def forward(self, s, a):
        h = self.enc(s)
        z = self.state(h)
        v = self.head(torch.cat([h, z], 1)).flatten()
        ctx = h[:, None, :].expand(-1, a.size(1), -1)
        pred = self.dynamics(torch.cat([ctx, self.a(a)], -1))
        q = self.head(torch.cat([ctx, pred], -1)).squeeze(-1)
        return v, q, z, pred


def targets(examples, labels):
    m = examples.data["meta"]
    y = torch.tensor(
        [
            0.5 if labels[k][0] is None else float(labels[k][0] == a)
            for k, a in m[:, 3:5].tolist()
        ]
    )
    # Follow the seat's own links to the first observation two turns later.
    target = examples.dest[:, 1].clone()
    later = examples.dest[target.clamp_min(0), 1]
    immediate = (target >= 0) & (m[target.clamp_min(0), 6] == m[:, 6] + 1)
    target[immediate] = later[immediate]
    return y, target


@torch.no_grad()
def assess(prob, y, seeds):
    err = (prob - y) ** 2
    return dict(
        rows=len(y),
        brier=err.mean().item(),
        deal_brier=torch.stack([err[seeds == s].mean() for s in seeds.unique()])
        .mean()
        .item(),
        accuracy=((prob > 0.5) == (y > 0.5)).float().mean().item(),
    )


def train(cache, out, seed, epochs):
    torch.set_num_threads(1)
    out.mkdir(parents=True, exist_ok=False)
    ex = Examples(cache)
    d = ex.data
    labels = outcomes()
    y, idx = targets(ex, labels)
    train = torch.where(~ex.valid)[0]
    test = torch.where(ex.valid)[0]
    s = d["state"]
    a = d["option"]
    table = ex.table
    seeds = d["meta"][:, 3]
    baseline = restore(BASE)
    with torch.no_grad():
        prior = baseline.value_parts(s[test, :LATENT])[0] * 0.5 + 0.5
    history = [dict(prior=assess(prior, y[test], seeds[test]))]
    print(history, flush=True)
    torch.manual_seed(seed)
    init = Critic()
    weights = {"control": 0, "temporal": 2, "predict": 8}
    nets = {k: copy.deepcopy(init) for k in weights}
    opts = {
        k: torch.optim.AdamW(n.parameters(), lr=0.001, weight_decay=0.03)
        for k, n in nets.items()
    }
    teachers = {
        k: copy.deepcopy(init.enc).eval().requires_grad_(False)
        for k in weights
        if weights[k]
    }
    scales = torch.ones(len(y))
    _, inv, cnt = seeds.unique(return_inverse=True, return_counts=True)
    scales = (128 / cnt[inv].float()).sqrt().clamp(0.3, 2.5)
    for ep in range(epochs):
        order = train[torch.randperm(len(train))]
        for i in order.split(512):
            j = ex.labels[i]
            action = torch.cat([a[j], table[d["card"][j]]], 1)[:, None]
            valid = idx[i] >= 0
            for k, net in nets.items():
                opt = opts[k]
                opt.zero_grad(set_to_none=True)
                value, q, z, pred = net(s[i], action)

                def cost(score):
                    return F.binary_cross_entropy_with_logits(
                        score, y[i], weight=scales[i]
                    )

                loss = cost(value) + 0.5 * cost(q[:, 0])
                if weights[k]:
                    target = teachers[k](s[idx[i].clamp_min(0)])
                    dist = (
                        2
                        - F.cosine_similarity(pred[:, 0], target)
                        - F.cosine_similarity(z, target)
                    )
                    loss = loss + weights[k] * (dist * valid).mean()
                loss.backward()
                nn.utils.clip_grad_norm_(net.parameters(), 1.0, error_if_nonfinite=True)
                opt.step()
                if k in teachers:
                    with torch.no_grad():
                        for t, p in zip(
                            teachers[k].parameters(), net.enc.parameters(), strict=True
                        ):
                            t.lerp_(p, 0.01)
        entry = {}
        for k, net in nets.items():
            with torch.no_grad():
                h = net.enc(s[test])
                prob = net.head(torch.cat([h, net.state(h)], 1)).flatten().sigmoid()
                entry[k] = assess(prob, y[test], seeds[test])
            torch.save(
                dict(
                    net=net.state_dict(),
                    base=digest(BASE),
                    epoch=ep + 1,
                    weight=weights[k],
                    seed=seed,
                ),
                out / f"{k}-{ep+1}.critic",
            )
        history.append(entry)
        (out / "metrics.json").write_text(json.dumps(history, indent=2))
        print(
            ep + 1, {k: round(v["deal_brier"], 4) for k, v in entry.items()}, flush=True
        )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("cache", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--epochs", default=5, type=int)
    p.add_argument("--seed", default=126, type=int)
    train(**vars(p.parse_args()))
