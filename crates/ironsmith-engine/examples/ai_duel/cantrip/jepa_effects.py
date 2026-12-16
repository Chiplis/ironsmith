"""Learn the effect of a choice on a future critic representation.

Use teacher trajectories first, then paired interventions from the same
hypothetical world. The payoff is a frozen readout of the predicted latent.
"""

import argparse, copy, gzip, json
from pathlib import Path
from collections import Counter
import torch
from torch import nn
from torch.nn import functional as F
from jepa_critic import Critic
from jepa_features import BASE, digest, restore
from jepa_policy import STATE, OPTION, Examples
from jepa_audit import features
from volume import draws


def read_critic(path):
    ck = torch.load(path, map_location="cpu", weights_only=True)
    if ck["base"] != digest(BASE):
        raise ValueError("wrong critic")
    net = Critic()
    net.load_state_dict(ck["net"])
    return net.requires_grad_(False).eval()


def embedding(net, state):
    h = net.enc(state)
    return net.head[:-1](torch.cat([h, net.state(h)], -1))


class Dynamics(nn.Module):
    def __init__(self):
        super().__init__()
        self.context = nn.Sequential(nn.Linear(STATE, 64), nn.LayerNorm(64), nn.SiLU())
        self.act = nn.Sequential(
            nn.Linear(OPTION + 64, 64), nn.LayerNorm(64), nn.SiLU()
        )
        self.body = nn.Sequential(
            nn.Linear(192, 96),
            nn.LayerNorm(96),
            nn.SiLU(),
            nn.Linear(96, 64),
            nn.SiLU(),
            nn.Linear(64, 32),
        )

    def forward(self, s, a):
        context = self.context(s)[:, None]
        action = self.act(a)
        return self.body(
            torch.cat([context.expand_as(action), action, action * context], -1)
        )


def paired(folder, start, stop, base, critic):
    rows = []
    panel = draws()
    settings = json.loads((folder / "settings.json").read_text())
    stats = Counter()
    for i in range(start, stop):
        with gzip.open(folder / f"{i:04}.json.gz") as f:
            g = json.load(f)
        if g["seed"] != settings["seed"] + 101 * i or tuple(g["pair"]) != tuple(
            panel[i % len(panel)]
        ):
            raise ValueError("pair mismatch")
        if g["error"]:
            stats["failed"] += 1
            continue
        for r in g["rows"]:
            left, right = r["ends"]
            if "winner" in left or "winner" in right:
                stats["terminal"] += 1
            elif left["x"] == right["x"]:
                stats["same"] += 1
            elif left["turn"] != right["turn"]:
                stats["different_turn"] += 1
            else:
                rows.append(r)
    stats["used"] = len(rows)
    print(start, stop, stats, flush=True)
    d = features(base, rows)
    ends = features(base, [v for r in rows for v in r["ends"]])
    picks = torch.tensor([r["options"] for r in rows])
    if (picks >= d["count"][:, None]).any() or (picks[:, 0] == picks[:, 1]).any():
        raise ValueError("invalid branch picks")
    idx = (d["count"].cumsum(0) - d["count"])[:, None] + picks
    action = torch.cat([d["option"][idx], base.table[d["card"][idx]]], -1)
    before = embedding(critic, d["state"])
    after = embedding(critic, ends["state"]).reshape(len(rows), 2, -1)
    return d["state"], action, after - before[:, None]


def difference(z):
    return z[:, 0] - z[:, 1]


def report(pred, target, read):
    delta = difference(target)
    decision = difference(pred)
    label = read(delta).flatten()
    value = read(decision).flatten()
    select = label.abs() > 0.2
    return dict(
        n=len(label),
        aligned=float(((delta * decision).sum(1) > 0).float().mean()),
        magnitude=float(label.abs().mean()),
        large=int(select.sum()),
        pair_accuracy=float(((value * label) > 0).float().mean()),
        large_accuracy=(
            float(((value * label)[select] > 0).float().mean())
            if select.any()
            else None
        ),
        error=float((value - label).abs().mean()),
    )


def run(cache, branches, critic_file, out, seed, train_count, test_count):
    torch.set_num_threads(1)
    out.mkdir(exist_ok=False, parents=True)
    ex = Examples(cache)
    d = ex.data
    base = restore(BASE)
    critic = read_critic(critic_file)
    weight = critic.head[-1].weight.detach()

    def read(h):
        return F.linear(h, weight)

    labels = torch.cat([embedding(critic, x) for x in d["state"].split(512)])
    train_idx = torch.where((ex.dest[:, 1] >= 0) & ~ex.valid)[0]
    xs, actions, paired_targets = paired(branches, 0, train_count, base, critic)
    torch.manual_seed(seed)
    direct = Dynamics()
    models = {"direct": direct, "latent": copy.deepcopy(direct)}
    opts = {k: torch.optim.AdamW(m.parameters(), lr=0.001) for k, m in models.items()}

    def step(state, options, target, pair):
        for k, m in models.items():
            opt = opts[k]
            opt.zero_grad(set_to_none=True)
            effect = m(state, options)

            def objective(x, y):
                scalar = F.smooth_l1_loss(read(x), read(y))
                if k == "direct":
                    return scalar
                return (
                    scalar
                    + F.smooth_l1_loss(x, y)
                    + 0.15 * (1 - F.cosine_similarity(x, y, dim=-1)).mean()
                )

            loss = objective(effect, target)
            if pair:
                loss = loss + 3 * objective(difference(effect), difference(target))
            loss.backward()
            nn.utils.clip_grad_norm_(m.parameters(), 1.0, error_if_nonfinite=True)
            opt.step()

    for epoch in range(3):
        for i in train_idx[torch.randperm(len(train_idx))].split(512):
            a = ex.labels[i]
            act = torch.cat([d["option"][a], base.table[d["card"][a]]], -1)[:, None]
            step(
                d["state"][i], act, (labels[ex.dest[i, 1]] - labels[i])[:, None], False
            )
        print("pretrained", epoch + 1, flush=True)
    for opt in opts.values():
        opt.param_groups[0]["lr"] = 0.0003
    for epoch in range(12):
        for i in torch.randperm(len(xs)).split(64):
            step(xs[i], actions[i], paired_targets[i], True)
    for k, m in models.items():
        torch.save(
            dict(
                model=m.state_dict(),
                weight=weight,
                net=digest(BASE),
                seed=seed,
                arm=k,
                critic=digest(critic_file),
                train_count=train_count,
            ),
            out / f"{k}.effect",
        )
    if test_count:
        evaluate(branches, critic_file, out, test_count)


@torch.no_grad()
def evaluate(branches, critic_file, out, test_count):
    base = restore(BASE)
    critic = read_critic(critic_file)
    reports = {}
    for name in ("latent", "direct"):
        ck = torch.load(out / f"{name}.effect", map_location="cpu", weights_only=True)
        if ck["critic"] != digest(critic_file):
            raise ValueError("critic mismatch")
        if not reports:
            start = ck["train_count"]
            s, a, target = paired(branches, start, start + test_count, base, critic)
        net = Dynamics()
        net.load_state_dict(ck["model"])
        reports[name] = report(net(s, a), target, lambda x: F.linear(x, ck["weight"]))
    print(reports)
    (out / "pairs.json").write_text(json.dumps(reports, indent=2))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for name in ["cache", "branches", "critic_file", "out"]:
        p.add_argument(name, type=Path)
    p.add_argument("--seed", type=int, default=126)
    p.add_argument("--train-count", type=int, default=48)
    p.add_argument("--test-count", type=int, default=48)
    run(**vars(p.parse_args()))
