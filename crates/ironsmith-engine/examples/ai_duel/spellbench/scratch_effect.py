"""Fit combat action differences to paired terminal outcomes on self-play deals."""

from pathlib import Path
import argparse, json, gzip, shutil, os
from collections import Counter
import numpy as np
import torch
from torch import nn
from scratch import actor, read, atomic, digest, Actor, pack, encode
from scratch_pairs import category, fingerprint


def features(ids, x):
    # Only policy-visible numbers, links, and keyword bits. No rollout scores.
    zone, _, obj, other = ids.unbind(-1)
    act = zone == 6
    attack = act & (x[:, :, 15] > 0)
    block = act & (x[:, :, 17] > 0)
    yes = attack | block

    def take(i):
        idx = (i * yes.long()).sum(1)
        return x.gather(1, idx[:, None, None].expand(-1, 1, x.size(2)))

    card = take(obj)
    isblock = block.any(1)[:, None]
    on = (zone == 2) & (x[:, :, 35] > 0)
    mine = on & (x[:, :, 26] > 0)
    foe = on & ~mine
    pointer = torch.arange(x.size(1), device=x.device)[None, :] == (
        other * yes.long()
    ).sum(1, keepdim=True)
    candidates = torch.where(isblock, pointer, foe & (x[:, :, 34] == 0))
    # Approximate legal evasion relations from the public keyword indicators.
    flying = (card[:, :, 48] > 0) & (x[:, :, 48] == 0) & (x[:, :, 49] == 0)
    shadow = card[:, :, 58] != x[:, :, 58]
    candidates = candidates & (isblock | (~flying & ~shadow))
    a = card[:, :, 42] * 10
    b = (card[:, :, 43] - card[:, :, 46]) * 10
    c = x[:, :, 42] * 10
    d = (x[:, :, 43] - x[:, :, 46]) * 10

    def damage(power, tough, source):
        return (power > 0) & ((power + 1e-4 >= tough) | (source[:, :, 52] > 0))

    hits = damage(a, d, card)
    takes = damage(c, b, x)
    first = card[:, :, 50:52].amax(2) > 0
    early = x[:, :, 50:52].amax(2) > 0
    dies = takes & ~(first & ~early & hits)
    kills = hits & ~(early & ~first & takes)

    def count(mask):
        return mask.float().sum(1, keepdim=True)

    def total(mask):
        return (mask * c).sum(1, keepdim=True)

    def high(y):
        return torch.where(candidates, y, torch.zeros_like(y)).amax(1, keepdim=True)

    state = x[:, 0]
    own = state[:, 2:3] * 20
    opp = state[:, 12:13] * 20
    rel = [
        count(candidates),
        high(c) / 4,
        high(d) / 4,
        high(c - b) / 4,
        high(d - a) / 4,
    ]
    for f in [dies & ~kills, dies & kills, ~dies & kills, ~dies & ~kills]:
        rel.extend([count(f & candidates).clamp(max=1), high(c * f) / 4])
    shared = [
        own / 20,
        opp / 20,
        state[:, 3:4],
        state[:, 13:14],
        count(mine) / 4,
        count(foe) / 4,
        total(mine) / 12,
        total(foe) / 12,
        total(mine & (x[:, :, 59] > 0)) / 12,
        total(foe & (x[:, :, 60] > 0)) / 12,
        (total(foe) >= own - 1e-4).float(),
        (total(mine) >= opp - 1e-4).float(),
        (a >= opp - 1e-4).float(),
        (high(c) >= own - 1e-4).float(),
        (count(candidates) == 0).float(),
        a / 4,
        b / 4,
        card[:, 0, 48:56],
    ]
    return torch.cat(shared + rel, 1), yes, isblock


class Effect(nn.Module):
    def __init__(self, width):
        super().__init__()
        self.weight = nn.Parameter(torch.zeros(2, width + 1))

    def forward(self, ids, x):
        f, yes, b = features(ids, x)
        w = self.weight[b[:, 0].long()]
        diff = (f * w[:, 1:]).sum(1, keepdim=True) + w[:, :1]
        return diff, yes


class Improved(Actor):
    def __init__(self, width):
        super().__init__()
        self.effect = Effect(width)

    def forward(self, ids, x, phase):
        y, v = super().forward(ids, x, phase)
        diff, yes = self.effect(ids, x)
        return (
            torch.where(
                yes.any(1, keepdim=True) & (ids[:, :, 0] == 6), yes.float() * diff, y
            ),
            v,
        )


from scratch_affinity import Affinity


class Tactical(Improved, Affinity):
    """Keep the spell target model and replace only attack and block menus."""


from scratch_context import Context


class ContextTactical(Improved, Context):
    """Apply learned combat to the contextual actor."""


def oriented(z):
    return (z["outcomes"][1] - z["outcomes"][0]) / 2


def fit(X, y, reg):
    # Logistic likelihood on decisive outcomes. Ties carry no preference.
    use = y != 0
    X = X[use]
    y = y[use]
    X = np.column_stack([np.ones(len(X)), X])
    w = np.zeros(X.shape[1])
    penalty = np.eye(len(w)) * reg
    penalty[0, 0] = 0.5
    for _ in range(20):
        prob = 1 / (1 + np.exp(-np.clip(X @ w, -30, 30)))
        g = X.T @ (np.abs(y) * prob - np.maximum(y, 0)) + penalty @ w
        H = X.T @ ((np.abs(y) * prob * (1 - prob))[:, None] * X) + penalty
        step = np.linalg.solve(H, g)
        w -= step
        if np.linalg.norm(step) < 1e-7:
            break
    return w


def dataset(folder, cards, rounds):
    records = []
    for i in range(rounds):
        with gzip.open(folder / f"{i:04}.json.gz") as f:
            group = json.load(f)
        if group["errors"]:
            raise ValueError("failed game in training collection")
        records.extend(group["records"])
    xs = []
    for i in range(0, len(records), 128):
        rows = []
        for z in records[i : i + 128]:
            row = encode(z["obs"], [(n, np.asarray(f)) for n, f in z["hist"]], cards)
            assert fingerprint(row) == z["hash"] and category(z["obs"]) == z["kind"]
            rows.append(row)
        ids, x, _ = pack(rows, "cpu")
        xs.append(features(ids, x)[0].numpy())
    return np.vstack(xs), np.array([oriented(z) for z in records]), records


def train(source, folder, dest, rounds, checkpoint=12000):
    path = source / f"{checkpoint}.pt"
    assert digest(path) == json.loads((folder / "config.json").read_text())["parent"]
    ck = read(path)
    X, y, records = dataset(folder, ck["state"]["cards"], rounds)
    isblock = np.array([r["kind"] == "block" for r in records])
    held = np.array([(r["seed"] // 128) % 5 == 0 for r in records])
    model = (Tactical if "affinity_since" in ck["state"] else Improved)(X.shape[1])
    assert model.load_state_dict(ck["model"], strict=False).missing_keys == [
        "effect.weight"
    ]
    stats = {}
    for j, name in enumerate(["attack", "block"]):
        train = (isblock == j) & ~held
        test = (isblock == j) & held
        assert train.any() and test.any()
        w = fit(X[train], y[train], 4.0)
        model.effect.weight.data[j].copy_(torch.tensor(w))
        decision = X @ w[1:] + w[0] > 0
        old = np.array([z["choice"] for z in records])
        stats[name] = dict(
            train=int(train.sum()),
            informative=int((train & (y != 0)).sum()),
            test=int(test.sum()),
            test_decisive=int((test & (y != 0)).sum()),
            old_correct=int((test & (y != 0) & (old == (y > 0))).sum()),
            new_correct=int((test & (y != 0) & (decision == (y > 0))).sum()),
            old_yes=float(old[test].mean()),
            new_yes=float(decision[test].mean()),
        )
    print(json.dumps(stats), flush=True)
    dest.mkdir(exist_ok=False)
    for f in [
        "actor",
        "pool.json",
        "pilot.json",
        "validation.jsonl.gz",
        path.name,
        "0.pt",
    ]:
        os.link(source / f, dest / f)
    cfg = dict(
        parent=digest(path),
        pairs=str(folder),
        rounds=rounds,
        heldout="seed // 128 mod 5 equals zero",
        stats=stats,
        regularization=4.0,
        width=X.shape[1],
    )
    atomic(dest / "config.json", cfg)
    ck["state"]["effect_width"] = X.shape[1]
    ck["model"] = model.state_dict()
    ck.pop("optimizer")
    ck["effect"] = cfg
    atomic(dest / "effect.pt", ck)
    os.link(dest / "effect.pt", dest / "latest.pt")


if __name__ == "__main__":
    torch.set_num_threads(1)
    p = argparse.ArgumentParser()
    for f in ["source", "folder", "dest"]:
        p.add_argument(f, type=Path)
    p.add_argument("--rounds", type=int, default=32)
    p.add_argument("--checkpoint", type=int, default=12000)
    train(**vars(p.parse_args()))
