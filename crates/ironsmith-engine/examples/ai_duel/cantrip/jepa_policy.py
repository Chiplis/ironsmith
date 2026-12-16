"""Learn to match a desired latent change to the predicted effect of each option."""

import argparse
import json
import math
from collections import defaultdict
from pathlib import Path
import time

import numpy as np
import torch
from torch import nn
from torch.nn import functional as F

from jepa_features import (
    BASE,
    PASS,
    CAST,
    encode,
    unpack,
    digest,
    restore,
    vocabulary_hash,
)
from search import Inference

# Summary = frozen Cantrip game token and pooled transformer output. The teacher
# encoder stays fixed across arms, so the prediction target cannot collapse.
LATENT = 128
STATE = 219
OPTION = 165


class Planner(nn.Module):
    def __init__(self, width=96, compact=False):
        super().__init__()
        w = width
        self.compact = compact
        self.context = nn.Sequential(
            nn.Linear(STATE - LATENT if compact else STATE, w),
            nn.LayerNorm(w),
            nn.SiLU(),
        )
        self.action = nn.Sequential(
            nn.Linear(OPTION if compact else OPTION + 64, w), nn.LayerNorm(w), nn.SiLU()
        )
        self.joint = nn.Sequential(
            nn.Linear(3 * w, w), nn.LayerNorm(w), nn.SiLU(), nn.Linear(w, w), nn.SiLU()
        )
        self.effect = nn.Linear(w, 2 * LATENT)
        self.goal = nn.Sequential(
            nn.Linear(w * 2, w), nn.SiLU(), nn.Linear(w, 2 * LATENT)
        )
        self.direct = nn.Linear(w, 1)

    def forward(self, state, option, card, prior):
        if self.compact:
            state = state[:, -(STATE - LATENT) :]
            option = option[:, :, -(OPTION - 64) :]
            prior = 0.0
        c = self.context(state)
        a = self.action(torch.cat([option, card], -1))
        context = c[:, None, :].expand_as(a)
        joint = self.joint(torch.cat([context, a, a * context], -1))
        effects = F.normalize(self.effect(joint).unflatten(-1, (2, LATENT)), dim=-1)
        goal = F.normalize(
            self.goal(torch.cat([c, a.mean(1)], 1)).unflatten(-1, (2, LATENT)), dim=-1
        )
        match = (effects * goal[:, None]).sum(-1)
        direct = self.direct(joint).squeeze(-1)
        score = 0.35 * prior + direct + 4 * match[:, :, 0] + 2 * match[:, :, 1]
        return score, effects, goal


def load_data(folder):
    stamp = json.loads((folder / "source.json").read_text())
    if stamp["net"] != digest(BASE) or stamp["vocab"] != vocabulary_hash():
        raise ValueError("incompatible encoder")
    data = defaultdict(list)
    nr = 0
    for prefix, count in [("teacher", 192), ("bridge", 24)]:
        for i in range(count):
            with np.load(folder / f"{prefix}-{i:04}.npz") as part:
                if part["digest"].item() != digest(Path(prefix) / f"{i:04}.json.gz"):
                    raise ValueError("input changed")
                for k in ("state", "option", "card", "prior", "count", "meta"):
                    v = part[k]
                    if k == "meta":
                        dest = v[:, 1:3]
                        dest[dest >= 0] += nr
                    data[k].append(v)
                nr += len(v)
    return {
        k: (
            torch.from_numpy(np.concatenate(v)).float()
            if k in ("state", "option", "prior")
            else torch.from_numpy(np.concatenate(v)).long()
        )
        for k, v in data.items()
    }


class Examples:
    def __init__(self, folder):
        self.data = d = load_data(folder)
        self.table = restore(BASE).table
        self.offset = d["count"].cumsum(0) - d["count"]
        self.truth = d["meta"][:, 0]
        self.labels = self.offset + self.truth
        self.passed = d["option"][:, 64 + PASS].bool()
        self.casts = d["option"][:, 94 + CAST].bool()
        self.valid = d["meta"][:, 5].bool()
        self.dest = d["meta"][:, 1:3]
        for h in range(2):
            j = self.dest[:, h]
            i = torch.where(j >= 0)[0]
            if (j[i] <= i).any() or not torch.equal(
                d["meta"][j[i], 3:6], d["meta"][i, 3:6]
            ):
                raise ValueError("cross-game or wrong seat")
        self.groups = {}
        for valid in [False, True]:
            self.groups[valid] = [
                torch.where((d["count"] == n) & (self.valid == valid))[0]
                for n in d["count"].unique().tolist()
            ]

    def batches(self, valid, seed):
        rng = np.random.default_rng(seed)
        blocks = []
        for group in self.groups[valid]:
            if len(group):
                if not valid:
                    group = group[rng.permutation(len(group))]
                blocks.extend(group.split(384))
        if not valid:
            rng.shuffle(blocks)
        d = self.data
        for idx in blocks:
            k = d["count"][idx[0]].item()
            positions = self.offset[idx, None] + torch.arange(k)
            y = self.truth[idx]
            phase = self.passed[positions].any(1)
            ispass = self.passed[self.labels[idx]]
            future = self.dest[idx]
            s = d["state"][idx]
            delta = d["state"][future.clamp_min(0), :LATENT] - s[:, None, :LATENT]
            mask = (future >= 0) & (delta.norm(dim=-1) > 1e-4)
            goal = F.normalize(delta, dim=-1)
            args = (
                s,
                d["option"][positions],
                self.table[d["card"][positions]],
                d["prior"][positions],
            )
            yield args, y, goal, mask, phase, ispass, self.passed[
                positions
            ], self.casts[positions]


def objective(out, y, target, mask, ispass, weight, shuffled=False):
    scores, effects, goal = out
    # Reduce the dominance of repeated teacher passes; identical in every arm.
    w = torch.where(ispass, 0.15, 1.0)
    ce = F.cross_entropy(scores, y, reduction="none")
    loss = (ce * w).mean()
    if not weight:
        return loss
    if shuffled:
        target = target.roll(1, 0)
    score = (effects * target[:, None]).sum(-1)
    picked = score[torch.arange(len(y)), y]
    # Other legal actions are distractors, not observed counterfactual outcomes.
    ranking = F.cross_entropy(score * 6, y[:, None].expand(-1, 2), reduction="none")
    latent = 2 - picked - (goal * target).sum(-1) + 0.4 * ranking
    return (
        loss + weight * (latent * mask * w[:, None] * torch.tensor([1.0, 0.5])).mean()
    )


@torch.no_grad()
def validate(models, examples):
    total = defaultdict(lambda: defaultdict(float))
    for args, y, target, mask, priority, ispass, passed, casts in examples.batches(
        True, 0
    ):
        for name, net in models.items():
            s, e, g = net(*args)
            scores = (e * target[:, None]).sum(-1)
            stats = total[name]
            for h in (0, 1):
                stats[f"actual{h}"] += (
                    ((scores[:, :, h].argmax(1) == y) & mask[:, h]).sum().item()
                )
                stats[f"paired{h}"] += mask[:, h].sum().item()
            for key, l in [
                ("main", s),
                ("prior", args[-1]),
                ("bias", args[-1] - 2.5 * (passed & casts.any(1, keepdim=True))),
            ]:
                pred = l.argmax(1)
                passed_pred = passed[torch.arange(len(y)), pred]
                stats[key + "_n"] += len(y)
                stats[key + "_correct"] += (pred == y).sum().item()
                stats[key + "_ce"] += F.cross_entropy(l, y, reduction="sum").item()
                stats[key + "_act"] += (priority & ~ispass).sum().item()
                stats[key + "_act_correct"] += (
                    ((pred == y) & priority & ~ispass).sum().item()
                )
                stats[key + "_miss"] += (passed_pred & ~ispass).sum().item()
                stats[key + "_overplay"] += (~passed_pred & ispass).sum().item()
    return total


def train(cache, out, seed, epochs, arms, compact=False):
    out.mkdir(parents=True, exist_ok=False)
    torch.set_num_threads(2)
    examples = Examples(cache)
    print("loaded", len(examples.truth), int(examples.valid.sum()), flush=True)
    models = {}
    opts = {}
    for name in arms:
        torch.manual_seed(seed)
        net = Planner(width=64 if compact else 96, compact=compact)
        models[name] = net
        opts[name] = torch.optim.AdamW(net.parameters(), lr=0.002)
    log = []
    for epoch in range(epochs):
        start = time.monotonic()
        for opt in opts.values():
            opt.param_groups[0]["lr"] = 0.002 * (0.25 + 0.75 * (1 - epoch / epochs))
        for args, y, goal, mask, _, ispass, _, _ in examples.batches(
            False, seed + epoch
        ):
            for name, net in models.items():
                opt = opts[name]
                opt.zero_grad(set_to_none=True)
                loss = objective(
                    net(*args), y, goal, mask, ispass, abs(arms[name]), arms[name] < 0
                )
                loss.backward()
                nn.utils.clip_grad_norm_(net.parameters(), 1, error_if_nonfinite=True)
                opt.step()
        val = validate(models, examples)
        log.append(val)
        print(
            epoch + 1,
            round(time.monotonic() - start, 1),
            {
                n: [
                    round(v[k], 2)
                    for k in (
                        "main_correct",
                        "main_ce",
                        "main_miss",
                        "main_overplay",
                        "actual0",
                        "actual1",
                    )
                ]
                for n, v in val.items()
            },
            flush=True,
        )
        (out / "metrics.json").write_text(json.dumps(log, indent=2))
        for name, net in models.items():
            torch.save(
                dict(
                    net=net.state_dict(),
                    seed=seed,
                    epoch=epoch + 1,
                    weight=arms[name],
                    base=digest(BASE),
                    vocab=vocabulary_hash(),
                    compact=compact,
                    table=examples.table if compact else None,
                ),
                out / f"{name}-{epoch+1}.jepa",
            )


class Policy:
    def __init__(self, spec):
        file, *opts = spec.split("@")
        ck = torch.load(file, map_location="cpu", weights_only=True)
        self.compact = ck.get("compact", False)
        if ck["vocab"] != vocabulary_hash() or (
            not self.compact and ck["base"] != digest(BASE)
        ):
            raise ValueError("wrong encoder")
        if self.compact and opts:
            raise ValueError("compact policy uses direct inference only")
        self.mix = float(opts[0]) if opts else 1.0
        self.bias = float(opts[1]) if len(opts) > 1 else 0.0
        self.base = None if self.compact else Inference(BASE)
        self.table = ck["table"] if self.compact else self.base.net.table
        self.net = Planner(width=64 if self.compact else 96, compact=self.compact)
        self.net.load_state_dict(ck["net"])
        self.net.eval()
        self.dynamics = None
        self.critic = None
        if len(opts) > 2:
            from jepa_effects import Dynamics, read_critic

            if len(opts) != 5:
                raise ValueError("expected planner@mix@bias@effect@critic@strength")
            effect_path, critic_path, strength = opts[2:]
            params = torch.load(effect_path, map_location="cpu", weights_only=True)
            if params["net"] != digest(BASE) or params["critic"] != digest(critic_path):
                raise ValueError("mismatched action model")
            self.critic = read_critic(critic_path)
            self.dynamics = Dynamics()
            self.dynamics.load_state_dict(params["model"])
            self.dynamics.eval()
            self.strength = float(strength)
            self.weight = params["weight"]

    @torch.inference_mode()
    def __call__(self, rows):
        if any("truth" in r for r in rows):
            raise ValueError("hidden labels")
        raw = [bytes.fromhex(r["x"]) for r in rows]
        x = unpack(raw)
        for i, b in enumerate(raw):
            if (
                b[0] != 4
                or b[5]
                or b[3] + b[4] != b[2]
                or b[4] < 2
                or not x["legal"][i, b[3] : b[2]].all()
            ):
                raise ValueError("unsupported observation or mask")
        f = encode(None if self.compact else self.base.net, x, serving=True)
        result = []
        j = 0
        for i, k in enumerate(f["count"]):
            opts = torch.from_numpy(f["option"][None, j : j + k])
            table = self.table[f["card"][None, j : j + k]]
            prior = (
                0.0 if self.compact else torch.from_numpy(f["prior"][None, j : j + k])
            )
            state = torch.from_numpy(f["state"][i : i + 1])
            s, _, _ = self.net(state, opts, table, prior)
            scores = self.mix * s + (1 - self.mix) * prior
            if self.dynamics is not None:
                # The same readout is used for current and future estimates.
                # The common current logit cancels in action comparisons.
                effect = self.dynamics(state, torch.cat([opts, table], -1))
                delta = F.linear(effect, self.weight).squeeze(-1)
                centered = delta - delta.mean(1, keepdim=True)
                scores += self.strength * centered.clamp(-0.5, 0.5)
                h = self.critic.enc(state)
                estimate = self.critic.head(torch.cat([h, self.critic.state(h)], -1))
                f["value"][i] = float(2 * estimate.sigmoid() - 1)
            if opts[:, :, 94 + CAST].any():
                scores -= self.bias * opts[:, :, 64 + PASS]
            probs = scores.softmax(-1)[0].numpy().astype(float)
            if not np.isfinite(probs).all():
                raise ValueError("invalid policy")
            if self.compact:
                # Direct-only adapter. Refuse search in the league driver.
                result.append((None, probs, None))
                j += k
                continue
            # Same per-copy belief prior as search.Inference. Reuse the forward
            # pass for the policy, value and belief heads.
            pool = np.flatnonzero((x["kind"][i] == 5) & (x["card"][i] != 0))
            weights = {}
            for t in pool:
                copies = max(1, round(float(x["nums"][i, t, 0]) * 4))
                logit = float(f["belief"][i, t])
                weights[self.base.names[x["card"][i, t]]] = (
                    math.exp(max(-2, min(2, logit))) / copies**0.5
                )
            result.append((float(f["value"][i]), probs, weights))
            j += k
        return result


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("cache", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--seed", type=int, default=126)
    p.add_argument("--compact", action="store_true")
    p.add_argument("--epochs", type=int, default=5)
    p.add_argument("--arms", type=json.loads, default={"plain": 0, "future": 1.0})
    train(**vars(p.parse_args()))
