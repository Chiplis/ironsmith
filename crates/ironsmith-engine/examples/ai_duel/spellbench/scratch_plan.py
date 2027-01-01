"""Public-board combat search with a terminal self-play outcome model.

Only candidate binary combat choices are changed. The game engine remains
authoritative. Bounded previews approximate a single blocker per attacker,
with no private hand, unannounced spells or triggered abilities.
"""

from pathlib import Path
import os, gzip, argparse, json
from itertools import product
from typing import NamedTuple
import numpy as np
import torch
from scratch import read, atomic, digest, pack, encode
from scratch_effect import fit
from scratch_affinity import Affinity


class Unit(NamedTuple):
    i: int
    p: int
    t: int
    flags: tuple
    tapped: bool
    sick: bool
    prior: bool
    attacking: bool
    link: int


def units(ids, x):
    sides = [[], []]
    for i in np.flatnonzero((ids[:, 0] == 2) & (x[:, 35] > 0)):
        f = x[i]
        sides[int(f[27])].append(
            Unit(
                int(i),
                max(0, round(float(f[42]) * 10)),
                round(float(f[43] - f[46]) * 10),
                tuple(int(v) for v in f[48:59]),
                bool(f[34]),
                bool(f[47]),
                bool(f[59]),
                bool(f[60]),
                int(ids[i, 3]),
            )
        )
    return sides


def side(life, hand, board):
    return [
        life / 10,
        min(life, 6) / 6,
        hand,
        len(board) / 3,
        sum(u.p for u in board) / 8,
        sum(u.t for u in board) / 8,
        sum(u.p for u in board if u.flags[0] or u.flags[10]) / 5,
        sum(u.p for u in board if u.flags[5]) / 5,
        sum(u.flags[2] for u in board) / 3,
        sum(u.flags[4] for u in board) / 3,
        sum(u.p for u in board if not u.tapped) / 8,
        sum(1 for u in board if not u.tapped) / 3,
    ]


def can_block(a, b):
    return (
        not b.tapped
        and (not a.flags[0] or b.flags[0] or b.flags[1])
        and a.flags[10] == b.flags[10]
    )


def exchange(a, b):
    # Result is attacking death, defending death, net life of A, net life of B.
    if b is None:
        dmg = a.p * (1 + a.flags[3])
        return False, False, dmg * a.flags[5], -dmg
    dead_a = dead_b = False
    hit_a = hit_b = life_a = life_b = 0
    for first in [True, False]:

        def strike(u):
            return u.p if u.flags[3] or bool(u.flags[2]) == first else 0

        ap = 0 if dead_a else strike(a)
        bp = 0 if dead_b or dead_a else strike(b)
        if dead_b and not a.flags[6]:
            ap = 0
        if a.flags[6]:
            life_b -= max(
                0, ap - (0 if dead_b else min(1 if a.flags[4] else b.t, b.t - hit_b))
            )
        life_a += ap * a.flags[5]
        life_b += bp * b.flags[5]
        hit_a += bp
        hit_b += ap
        dead_a |= hit_a >= a.t or bool(bp and b.flags[4])
        dead_b |= hit_b >= b.t or bool(ap and a.flags[4])
    return dead_a, dead_b, life_a, life_b


def plan(ids, x, w):
    choices = np.flatnonzero((ids[:, 0] == 6) & ((x[:, 15] + x[:, 17]) > 0))
    if len(choices) != 1:
        return None
    j = choices[0]
    defending = bool(x[j, 17])
    obj, other = map(int, ids[j, 2:4])
    boards = units(ids, x)
    a, b = boards[:: (-1 if defending else 1)]
    if len(a) > 5 or len(b) > 5 or len(a) + len(b) > 8:
        return None
    life = [round(float(x[0, i]) * 20) for i in [2, 12]]
    hands = [float(x[0, i]) for i in [3, 13]]
    if defending:
        life.reverse()
        hands.reverse()
    available = [u for u in b if not u.tapped]
    attackers = [
        u
        for u in a
        if (u.attacking if defending else not u.tapped and (not u.sick or u.flags[8]))
    ]
    if not attackers or any(u.flags[9] for u in attackers):
        return None
    if defending:
        if not any(u.i == other for u in attackers) or not any(
            v.i == obj for v in available
        ):
            return None
        if any(v.link == other for v in available):
            return None
    elif not any(u.i == obj for u in attackers):
        return None
    variants = [
        (True,) if defending or u.prior else (False,) if u.i < obj else (False, True)
        for u in attackers
    ]
    best = [-float("inf")] * 2
    weights = w[1:]
    counter = 0
    for bits in product(*variants):
        team = [u for u, yes in zip(attackers, bits) if yes]
        tapped = {u.i for u in team if not u.flags[7]}
        menus = []
        for u in team:
            locked = [v for v in available if v.link == u.i]
            if len(locked) > 1:
                return None
            if locked:
                menus.append(locked)
                continue
            opts = [None]
            for v in available:
                if v.link or not can_block(u, v):
                    continue
                if defending and (u.i < other or (u.i == other and v.i < obj)):
                    continue
                opts.append(v)
            menus.append(opts)
        worst = float("inf")
        for assignments in product(*menus):
            occupied = [v.i for v in assignments if v]
            if len(occupied) != len(set(occupied)):
                continue
            counter += 1
            if counter > 768:
                return None
            da = set()
            db = set()
            la, lb = life
            accepted = False
            for u, v in zip(team, assignments):
                if defending and u.i == other and v and v.i == obj:
                    accepted = True
                dead_a, dead_b, gain_a, gain_b = exchange(u, v)
                la += gain_a
                lb += gain_b
                if dead_a:
                    da.add(u.i)
                if dead_b:
                    db.add(v.i)
            if la <= 0 or lb <= 0:
                score = 0.0 if la <= 0 and lb <= 0 else 100.0 if lb <= 0 else -100.0
            else:
                # The defender untaps next. Evaluate from that player's
                # perspective using a predictor fit at pre-attack decisions.
                left = [
                    u._replace(tapped=u.tapped or u.i in tapped)
                    for u in a
                    if u.i not in da
                ]
                right = [u._replace(tapped=False) for u in b if u.i not in db]
                f = side(lb, hands[1], right) + side(la, hands[0], left)
                score = -float(w[0] + np.dot(weights, f))
            if defending:
                best[int(accepted)] = max(best[int(accepted)], -score)
            else:
                worst = min(worst, score)
        if not defending:
            pick = int(any(u.i == obj for u in team))
            best[pick] = max(best[pick], worst)
    if not np.isfinite(best).all() or abs(best[0] - best[1]) < 1e-6:
        return None
    return int(best[1] > best[0])


class Planner(Affinity):
    def __init__(self):
        super().__init__()
        self.register_buffer("board_value", torch.zeros(25))

    def forward(self, ids, x, phase):
        y, v = super().forward(ids, x, phase)
        for i in torch.where(
            (((x[:, :, 15] + x[:, :, 17]) > 0) & (ids[:, :, 0] == 6)).any(1)
        )[0].tolist():
            pick = plan(ids[i].numpy(), x[i].numpy(), self.board_value.numpy())
            if pick is not None:
                indices = torch.where(ids[i, :, 0] == 6)[0]
                assert len(indices) == 2
                y[i, indices[pick]] = y[i, indices].max() + 1
        return y, v


def train(root, source, n, dest):
    path = source / f"{n}.pt"
    ck = read(path)
    X = []
    y = []
    test = []
    for folder in ["pairs01", "pairs40"]:
        for f in sorted((root / folder).glob("*.json.gz")):
            with gzip.open(f) as stream:
                g = json.load(stream)
            for z in g["records"]:
                if z["kind"] == "block":
                    continue
                ids, x, *_ = encode(z["obs"], z["hist"], ck["state"]["cards"])
                a, b = units(ids, x)
                X.append(
                    side(round(float(x[0, 2]) * 20), x[0, 3], a)
                    + side(round(float(x[0, 12]) * 20), x[0, 13], b)
                )
                y.append(z["outcomes"][z["choice"]])
                test.append((z["seed"] // 128) % 5 == 0)
    X, y, t = map(np.asarray, [X, y, test])
    w = fit(X[~t], y[~t], 3.0)
    accuracy = float(((X[t] @ w[1:] + w[0] > 0) == (y[t] > 0)).mean())
    print(len(X), int(t.sum()), accuracy, w, flush=True)
    dest.mkdir(exist_ok=False)
    for name in [
        "pool.json",
        "pilot.json",
        "actor",
        "validation.jsonl.gz",
        "0.pt",
        path.name,
    ]:
        os.link(source / name, dest / name)
    model = Planner()
    assert model.load_state_dict(ck["model"], strict=False).missing_keys == [
        "board_value"
    ]
    model.board_value.copy_(torch.tensor(w))
    ck["model"] = model.state_dict()
    ck.pop("optimizer")
    ck["board_search"] = dict(
        parent=digest(path),
        source=str(path),
        positions=len(X),
        held=int(t.sum()),
        accuracy=accuracy,
        reg=3.0,
    )
    atomic(dest / "config.json", ck["board_search"])
    atomic(dest / "effect.pt", ck)
    os.link(dest / "effect.pt", dest / "latest.pt")


if __name__ == "__main__":
    torch.set_num_threads(1)
    p = argparse.ArgumentParser()
    for k in ["root", "source", "dest"]:
        p.add_argument(k, type=Path)
    p.add_argument("--n", type=int, required=True)
    train(**vars(p.parse_args()))
