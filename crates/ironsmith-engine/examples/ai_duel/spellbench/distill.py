"""Distill public-position and private-hand values from four frozen teachers."""
import collections
import json
import sys
from pathlib import Path

import numpy as np


def side_features(side, enemy_life, active):
    life, hand_count, field = side
    lands = sum(c[1] for c in field)
    bodies = [c for c in field if c[2]]
    attack = sum(max(0, c[4]) for c in bodies)
    return [
        float(active), min(life, 28) / 10, min(life, 8) / 4, hand_count / 4,
        min(lands, 3) / 3, min(lands, 8) / 6,
        (len(field) - lands - len(bodies)) / 4, len(bodies) / 4, attack / 8,
        sum(max(0, c[5]) for c in bodies) / 8,
        max([0] + [c[4] for c in bodies]) / 4,
        sum(max(0, c[4]) for c in bodies if not c[3]) / 8,
        min(1., attack / max(1, enemy_life)), float(attack >= enemy_life),
    ]


def features(row, index):
    p, active, _, sides, hand, _ = row
    x = np.zeros(29 + 2 * len(index))
    x[0] = 1.
    for i, side in enumerate(sides):
        x[1+i*14:15+i*14] = side_features(side, sides[1-i][0], (p ^ i) == active)
        for name, *_ in side[2]:
            if name in index:
                x[29 + 2 * index[name]] += 1 - 2 * i
    for name in hand:
        if name in index:
            x[30 + 2 * index[name]] += 1
    return x


def train(path, output):
    # Split by game, before extracting either seat's observations. Reserve a
    # complete rotation, so validation contains every ordered matchup.
    games = [json.loads(line) for line in Path(path).read_text().splitlines()]
    if len(games) < 128 or len(games) % 64 or any(g.get("error") for g in games):
        raise ValueError("need at least two complete rotations")
    if len({g["seed"] for g in games}) != len(games):
        raise ValueError("duplicated deal")
    for start in range(0, len(games), 64):
        if {tuple(g["pair"]) for g in games[start:start+64]} != {(a,b) for a in range(8) for b in range(8)}:
            raise ValueError("incomplete matchup rotation")
    split = len(games) - 64
    count = collections.Counter()
    for game in games[:split]:
        for _, _, _, sides, hand, _ in game["rows"]:
            count.update(hand)
            count.update(c[0] for side in sides for c in side[2])
    index = {name: i for i, name in enumerate(sorted(k for k, v in count.items() if v >= 15))}
    rows, outcomes, teacher, training = [], [], [], []
    for i, game in enumerate(games):
        for row in game["rows"]:
            rows.append(features(row, index))
            outcomes.append(.5 if game["winner"] is None else float(game["winner"] == row[0]))
            teacher.append(outcomes[-1] if row[-1] is None else np.clip((row[-1] + 1) / 2, 0., 1.))
            training.append(i < split)
    x, y, prior, fit = map(np.array, (rows, outcomes, teacher, training))
    # Regularized logistic regression, fitted by Newton steps on soft labels.
    a, target = x[fit], (.7 * prior + .3 * y)[fit]
    penalty = np.diag([1.] + [6.] * 28 + [32.] * (2 * len(index)))
    w = np.zeros(x.shape[1])
    sigmoid = lambda v: 1. / (1. + np.exp(-np.clip(v, -30, 30)))
    for _ in range(8):
        pred = sigmoid(a @ w)
        hess = a.T @ ((pred * (1 - pred))[:, None] * a) + penalty
        w -= np.linalg.solve(hess, a.T @ (pred - target) + penalty @ w)
    predictions = sigmoid(x[~fit] @ w)
    brier = np.mean((predictions - y[~fit])**2)
    print(dict(games=split, positions=len(a), cards=len(index), held_out=len(predictions), brier=float(brier)))
    if not np.isfinite(w).all() or not brier < .25:
        raise ValueError("nonfinite weights or no advantage over 50/50")
    rounded = np.round(w, 7).tolist()
    model = [rounded[:29], {k: rounded[29+2*i:31+2*i] for k, i in index.items()}]
    Path(output).write_text(json.dumps(model, separators=(",", ":")) + "\n")


if __name__ == "__main__":
    train(*sys.argv[1:])
