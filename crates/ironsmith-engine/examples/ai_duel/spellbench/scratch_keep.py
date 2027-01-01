"""Fit a first-mulligan comparison from logged self-play only."""

import json, os, argparse
from pathlib import Path
from collections import Counter
import torch
from torch import nn
import numpy as np
from scratch import Actor, read, atomic, digest
from scratch_hands import hands


class Keep(Actor):
    def __init__(self):
        super().__init__()
        self.register_buffer("hand_delta", torch.zeros(256))
        self.register_buffer("by_lands", torch.zeros(8))

    def forward(self, ids, x, phase):
        y, v = super().forward(ids, x, phase)
        zone = ids[:, :, 0]
        prompt = ((zone == 6) & (x[:, :, 12] > 0)).any(1) & ~(zone == 7).any(1)
        hand = zone == 1
        lands = (hand & (x[:, :, 36] > 0)).long().sum(1).clamp(max=7)
        delta = self.by_lands[lands] + (
            self.hand_delta[ids[:, :, 1]] * hand.float()
        ).sum(1)
        return (
            torch.where(prompt[:, None] & (zone == 6), x[:, :, 13] * delta[:, None], y),
            v,
        )


def logs(root, limit):
    for dr, low, high in [
        ("run01", 2000, 10000),
        ("matched10", 10000, 12000),
        ("control20", 12000, limit),
    ]:
        for f in sorted((root / dr).glob("batch-*.json")):
            cursor = int(f.stem.split("-")[1])
            if not low <= cursor < high:
                continue
            for g in json.loads(f.read_text()):
                assert not g["error"] and g["winner"] in [0, 1]
                yield cursor, g


def collect(root, limit):
    check = json.loads((root / "hand-check.json").read_text())
    assert check == dict(ordered=True, checked=128)
    pool = json.loads((root / "matched10/pool.json").read_text())
    decks = pool["decks"]
    names = read(root / "matched10/12000.pt")["state"]["cards"]
    rows = []
    for cursor, g in logs(root, limit):
        for s, hand in enumerate(hands(decks, g["pair"], g["seed"], True)):
            if g["roles"][s] != "live":
                continue
            rival = g["roles"][1 - s]
            lands = sum("Land" in pool["cards"][name].splitlines()[0] for name in hand)
            redraw = bool(g["events"][s].get("mulligans", 0))
            row = np.zeros(256 + 8 + 8 + 8 + 6)
            row[264 + g["pair"][s]] = 1
            row[272 + g["pair"][1 - s]] = 1
            row[-6:] = [
                1,
                s,
                cursor / 20000,
                rival == "live",
                0 if rival == "live" else (cursor - rival) / 20000,
                redraw,
            ]
            if not redraw:
                row[256 + lands] = 1
                for name in hand:
                    row[names[name]] += 1
            rows.append((row, g["winner"] == s, lands, redraw, cursor))
    return rows


def train(root, dest, limit=17000):
    rows = collect(root, limit)
    X = np.stack([r[0] for r in rows])
    y = np.array([r[1] for r in rows], float)
    test = np.array([r[-1] >= limit - 2000 for r in rows])
    redraw = np.array([r[3] for r in rows])
    lands = np.array([r[2] for r in rows])

    def fit(ix):
        x = X[ix]
        w = np.zeros(x.shape[1])
        reg = np.diag([80.0] * 256 + [3.0] * 8 + [5.0] * 16 + [0.5] * 6)
        for _ in range(10):
            p = 1 / (1 + np.exp(-x @ w))
            step = np.linalg.solve(
                x.T @ ((p * (1 - p))[:, None] * x) + reg, x.T @ (p - y[ix]) + reg @ w
            )
            w -= step
            if np.linalg.norm(step) < 1e-6:
                break
        return w

    w = fit(~test)
    d = X[:, :264] @ w[:264] - w[-1]
    stats = {}
    for k in range(8):
        ix = test & ~redraw & (lands == k)
        stats[k] = dict(
            n=int(ix.sum()), won=int(y[ix].sum()), would_redraw=int((d[ix] < 0).sum())
        )
    w = fit(np.ones(len(rows), dtype=bool))
    path = root / "matched10/12000.pt"
    ck = read(path)
    model = Keep()
    assert model.load_state_dict(ck["model"], strict=False).missing_keys == [
        "hand_delta",
        "by_lands",
    ]
    model.hand_delta.copy_(torch.tensor(w[:256]))
    model.by_lands.copy_(torch.tensor(w[256:264] - w[-1]))
    cfg = dict(
        parent=digest(path),
        training_end=limit,
        observations=len(rows),
        redraws=int(redraw.sum()),
        chronological_check=stats,
    )
    print(json.dumps(cfg))
    dest.mkdir(exist_ok=False)
    for f in [
        "12000.pt",
        "0.pt",
        "validation.jsonl.gz",
        "pool.json",
        "pilot.json",
        "actor",
    ]:
        os.link(root / "matched10" / f, dest / f)
    ck.pop("optimizer")
    ck["keep"] = cfg
    ck["model"] = model.state_dict()
    atomic(dest / "config.json", cfg)
    atomic(dest / "effect.pt", ck)
    os.link(dest / "effect.pt", dest / "latest.pt")


if __name__ == "__main__":
    torch.set_num_threads(1)
    p = argparse.ArgumentParser()
    p.add_argument("root", type=Path)
    p.add_argument("dest", type=Path)
    p.add_argument("--limit", type=int, default=17000)
    train(**vars(p.parse_args()))
