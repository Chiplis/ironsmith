"""Offline opening-hand outcome estimates. No seeds or deal order in forward."""

from pathlib import Path
import json, os, argparse
from collections import Counter
import numpy as np
import torch
from scratch import Arena, play, actor, read, atomic, digest, schedule
from scratch_effect import ContextTactical

MASK = (1 << 64) - 1


def shuffle(names, seed):
    for j in range(len(names) - 1, 0, -1):
        seed = (seed + 0x9E3779B97F4A7C15) & MASK
        z = ((seed ^ (seed >> 30)) * 0xBF58476D1CE4E5B9) & MASK
        z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & MASK
        k = (z ^ (z >> 31)) % (j + 1)
        names[j], names[k] = names[k], names[j]
    return seed


def openings(pool, pair, key, depths):
    order = key
    for s, i in enumerate(pair):
        names = pool[i].copy()
        order = shuffle(names, order)
        rng = key ^ 0x26BF12A438DDA12A ^ (s << 62)
        for n in range(depths[s] + 1):
            yield s, n, names[-7:][::-1]
            if n < depths[s]:
                names[-7:] = names[-7:][::-1]
                rng = shuffle(names, rng)


def decks(root):
    return [
        [n for n in sorted(d["main"]) for i in range(d["main"][n])]
        for d in json.loads((root / "pool.json").read_text())["decks"]
    ]


class Verify(Arena):
    def __init__(self, *args):
        super().__init__(*args)
        self.seen = {}

    def predict(self, requests):
        normal = []
        for req in requests:
            conn, hist, key, s, (obs, row) = req
            stage = len(hist[s])
            if stage <= 3:
                ids, x, _, start, n = row
                assert n == 2 and x[start, 13] and x[start + 1, 12]
                self.seen[key, s, stage] = [
                    name for z, name, *_ in obs["cards"] if z == 1
                ]
                k = int(stage < 3)
                hist[s].append((ids[start + k, 1], x[start + k].copy()))
                self.samples[key].append((s, k, None))
                conn.sendall(bytes([k]))
            else:
                normal.append(req)
        if normal:
            super().predict(normal)


def verify(root):
    source = root / "context110"
    path = source / "110000.pt"
    tasks = [
        [1440000000 + i * 2, p] for i, (_, p) in enumerate(schedule(8, 1440000000, 1))
    ]
    games, s, _ = play(
        source,
        actor(path),
        read(path)["state"]["cards"],
        tasks,
        {i: ["live"] * 2 for i, p in tasks},
        {},
        5,
        False,
        Verify,
    )
    pool = decks(source)
    valid = Counter()
    for key, pair in tasks:
        for seat, i, names in openings(pool, pair, key, [3, 3]):
            valid[i] += names == s.seen[key, seat, i]
    print(valid, flush=True)
    assert [valid[i] for i in range(4)] == [128] * 4
    atomic(
        root / "london-check.json",
        dict(
            verified=sum(valid.values()),
            game_errors=sum(bool(g["error"]) for g in games),
        ),
    )


class London(ContextTactical):
    def __init__(self, width):
        super().__init__(width)
        self.register_buffer("opening_card", torch.zeros(256))
        self.register_buffer("opening_lands", torch.zeros(4, 8))

    def forward(self, ids, x, phase):
        out, val = super().forward(ids, x, phase)
        zone = ids[:, :, 0]
        hist = zone == 7
        depth = hist.long().sum(1)
        initial = (depth <= 3) & (~(hist & (x[:, :, 12] == 0)).any(1))
        initial = initial & ((zone == 6) & (x[:, :, 12] > 0)).any(1)
        hand = zone == 1
        count = (hand & (x[:, :, 36] > 0)).long().sum(1).clamp(max=7)
        delta = self.opening_lands[depth.clamp(max=3), count] + (
            self.opening_card[ids[:, :, 1]] * hand
        ).sum(1)
        return (
            torch.where(
                initial[:, None] & (zone == 6), x[:, :, 13] * delta[:, None], out
            ),
            val,
        )


def observations(root, names):
    assert json.loads((root / "london-check.json").read_text())["verified"] == 512
    pool = decks(root / "context110")
    types = json.loads((root / "context110/pool.json").read_text())["cards"]
    lands = {k for k, v in types.items() if "Land" in v.splitlines()[0]}
    data = []
    for dr in [
        "control20",
        "affinity25",
        "slow30",
        "slow40",
        "slow50",
        "slow60",
        "slow70",
        "slow75",
        "slow80",
        "slow90",
        "slow100",
        "context110",
    ]:
        for f in sorted((root / dr).glob("batch-*.json")):
            for g in json.loads(f.read_text()):
                if g["error"] or g["winner"] is None:
                    continue
                depth = [int(e.get("mulligans", 0)) for e in g["events"]]
                for s, n, hand in openings(
                    pool, g["pair"], g["seed"], [min(d, 3) for d in depth]
                ):
                    if g["roles"][s] != "live":
                        continue
                    rival = g["roles"][1 - s]
                    r = 1 if rival == "live" else 2 if rival == "effect" else 0
                    lag = 0 if r else (int(f.stem[6:]) - rival) / 100000
                    data.append(
                        (
                            s,
                            *g["pair"][:: 1 if s == 0 else -1],
                            r,
                            lag,
                            int(f.stem[6:]) / 100000,
                            n,
                            int(n < depth[s]),
                            sum(k in lands for k in hand),
                            int(g["winner"] == s),
                            *[names[k] for k in hand],
                        )
                    )
    return np.asarray(data)


def fit_hands(data, names):
    seat, own, foe, r, lag, era, depth, redraw, lands, y = data[:, :10].T
    n = len(names) + 2
    X = np.zeros((len(data), n + 32 + 4 + 16 + 3 + 3))
    idx = np.arange(len(X))
    keep = redraw == 0
    for j in range(10, 17):
        X[idx[keep], data[keep, j].astype(int)] += 1
    X[idx[keep], n + (8 * depth[keep] + lands[keep]).astype(int)] = 1
    X[idx[~keep], n + 32 + depth[~keep].astype(int)] = 1
    X[idx, n + 36 + own.astype(int)] = 1
    X[idx, n + 44 + foe.astype(int)] = 1
    X[idx, n + 52 + r.astype(int)] = 1
    X[:, -3:] = np.stack([seat, lag, era], 1)
    w = np.zeros(X.shape[1])
    reg = np.diag([150.0] * n + [7.0] * 32 + [1.0] * 4 + [4.0] * 16 + [1.0] * 6)
    for _ in range(10):
        p = 1 / (1 + np.exp(-X @ w))
        step = np.linalg.solve(
            X.T @ ((p * (1 - p))[:, None] * X) + reg, X.T @ (p - y) + reg @ w
        )
        w -= step
        if np.linalg.norm(step) < 1e-7:
            break
    return w[:n], w[n : n + 32].reshape(4, 8) - w[n + 32 : n + 36, None]


def train(root, base, dest):
    path = base / "effect.pt"
    ck = read(path)
    names = ck["state"]["cards"]
    data = observations(root, names)
    card, land = fit_hands(data, names)
    model = London(ck["state"]["effect_width"])
    assert model.load_state_dict(ck["model"], strict=False).missing_keys == [
        "opening_card",
        "opening_lands",
    ]
    model.opening_card[: len(card)].copy_(torch.tensor(card))
    model.opening_lands.copy_(torch.tensor(land))
    cfg = dict(
        source=str(path),
        parent=digest(path),
        observations=len(data),
        depths=np.bincount(data[:, 6].astype(int)).tolist(),
        redraws=int(data[:, 7].sum()),
    )
    print(cfg, flush=True)
    ck["london"] = cfg
    ck["model"] = model.state_dict()
    dest.mkdir(exist_ok=False)
    for f in [
        "pool.json",
        "actor",
        "pilot.json",
        "0.pt",
        "validation.jsonl.gz",
        "110000.pt",
    ]:
        os.link(base / f, dest / f)
    atomic(dest / "config.json", cfg)
    atomic(dest / "effect.pt", ck)
    os.link(dest / "effect.pt", dest / "latest.pt")


if __name__ == "__main__":
    torch.set_num_threads(1)
    p = argparse.ArgumentParser()
    for k in ["root", "base", "dest"]:
        p.add_argument(k, type=Path)
    train(**vars(p.parse_args()))
