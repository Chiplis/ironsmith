"""Learn an acting-seat evaluation at turn boundaries from v115 self-play."""

import argparse
from collections import defaultdict
from copy import deepcopy
import gzip
import json
from pathlib import Path

import numpy as np
import torch
from torch import nn
from torch.nn import functional as F
from jepa_features import unpack, digest, BATTLE
from jepa_advantage import points
from volume import draws


def positions(raw):
    """Summarize public resources, clocks, combat and the player's own hand."""
    d = unpack(raw)
    n = d["nums"]
    c = d["cats"]
    card = d["kind"] == 3
    p = n[:, 1:3]
    me = p[:, :, 18].argmax(1)
    who = np.arange(len(raw))
    zone, ctrl = c[:, :, 0], c[:, :, 2]
    field = card & (zone == BATTLE)
    land = n[:, :, 8] > 0
    bodies = n[:, :, 5] > 0
    ready = n[:, :, 76] == 0
    power = (8 * n[:, :, 0]).clip(0, 16) * (1 + n[:, :, 26]) * (1 - n[:, :, 30])
    toughness = (8 * (n[:, :, 1] - n[:, :, 69])).clip(0, 16)
    mv = (8 * n[:, :, 3]).clip(0, 10)

    def side(seat):
        player = p[who, me if seat == 1 else 1 - me]
        mine = field & (ctrl == seat)
        army = mine & bodies
        mana = mine & land
        other = mine & ~land & ~bodies
        evasion = army & ((n[:, :, 21] + n[:, :, 34]) > 0)
        life = player[:, 0] * 16
        cards = player[:, 12] * 8

        def total(m):
            return m.sum(axis=1)

        return np.stack(
            [
                life.clip(0, 32) / 20,
                np.minimum(life, 8) / 8,
                player[:, 1],
                player[:, 2],
                player[:, 19],
                cards / 6,
                player[:, 13],
                player[:, 14],
                total(mana) / 6,
                np.minimum(total(mana), 3) / 3,
                total(mana & ready) / 5,
                total(other) / 5,
                total(other * mv) / 10,
                total(army) / 5,
                total(army * power) / 10,
                total(army * toughness) / 10,
                total(army * mv) / 10,
                total(army & ready) / 4,
                total(army * ready * power) / 10,
                total(evasion * power) / 8,
                total(army * n[:, :, 28] * power) / 8,
                (army * power).max(1) / 6,
                (army * toughness).max(1) / 6,
                total(mine * n[:, :, 72]),
                total(mine * n[:, :, 70]),
                total(mine * n[:, :, 75]),
                total(mine * n[:, :, 6]) / 4,
                total(mine * n[:, :, 4]) / 4,
                total(mine * n[:, :, 9]) / 3,
                total(army * n[:, :, 27]) / 3,
                total(army * n[:, :, 24] * power) / 10,
                total(army * (n[:, :, 25] + n[:, :, 33])) / 3,
                total(mine * n[:, :, 79]) / 4,
                total(mine & ~land & ~ready) / 4,
            ],
            1,
        )

    ours = side(1)
    theirs = side(2)
    hand = card & (zone == 2) & (c[:, :, 1] == 1)
    supply = (field & land & (ctrl == 1)).sum(1) + (hand & land).any(1)
    cheap = hand & ~land & (mv <= supply[:, None])

    def count(m):
        return m.sum(1) / 4

    private = np.stack(
        [
            count(hand & land),
            count(hand & ~land),
            count(hand & bodies),
            count(cheap),
            count(cheap & bodies),
            count(hand * mv) / 4,
            count(hand * n[:, :, 7]),
            count(hand * n[:, :, 10]),
            n[:, 0, 0],
        ],
        1,
    )

    def clocks(att, defense):
        dmg = att[:, 14] * 10
        need = defense[:, 0] * 20
        return np.stack(
            [
                (dmg - need).clip(-8, 8) / 8,
                (dmg >= need),
                np.maximum(0, att[:, 13] - defense[:, 17] * 0.8),
                dmg / np.maximum(need, 4),
            ],
            1,
        )

    x = np.column_stack(
        [
            ours,
            theirs,
            ours - theirs,
            private,
            clocks(ours, theirs),
            clocks(theirs, ours),
        ]
    )
    if not np.isfinite(x).all():
        raise ValueError("invalid state")
    return x.clip(-4, 4).astype("f")


class Position(nn.Module):
    def __init__(self, width):
        super().__init__()
        self.body = nn.Sequential(
            nn.Linear(width, 64), nn.SiLU(), nn.Linear(64, 32), nn.LayerNorm(32)
        )
        self.predictors = nn.ModuleList(
            [
                nn.Sequential(nn.Linear(32, 48), nn.SiLU(), nn.Linear(48, 32))
                for _ in (2, 4)
            ]
        )
        self.value = nn.Linear(32, 1)

    def forward(self, x):
        z = self.body(x)
        return self.value(z).squeeze(1)


def collect(count, transform=positions, *, matching=False):
    raw, labels, groups, future, contexts = [], [], [], [], []
    pairs = draws()
    ids = set()
    for j in range(count):
        with gzip.open(f"teacher/{j:04}.json.gz") as f:
            games = json.load(f)
        for d in games:
            pair = tuple(d["pair"])
            if pair != pairs[j % len(pairs)] or d["seed"] in ids:
                raise ValueError("wrong training split")
            ids.add(d["seed"])
            if d["error"] or "winner" not in d:
                continue
            # Last visible observation per seat per turn approximates a boundary.
            # Hidden data collected by the teacher never enter the features.
            ends = {}
            for r in d["rows"]:
                ends[r["actor"], r["turn"]] = r["x"]
            indexes = {k: i + len(raw) for i, k in enumerate(ends)}
            for (seat, turn), x in ends.items():
                raw.append(bytes.fromhex(x))
                labels.append(points(d["winner"], seat))
                groups.append(pairs.index(pair))
                if matching:
                    contexts.append((pairs.index(pair), seat, turn))
                future.append(
                    [indexes.get((seat, turn + delta), -1) for delta in (2, 4)]
                )
    x = np.concatenate([transform(raw[i : i + 128]) for i in range(0, len(raw), 128)])
    data = (
        torch.from_numpy(x),
        torch.tensor(labels, dtype=torch.float),
        torch.tensor(groups),
        torch.tensor(future),
    )
    return (*data, contexts) if matching else data


def fit(data, mask, seed, weight, epochs):
    x, y, groups, links = data
    torch.manual_seed(seed)
    net = Position(x.size(1))
    teacher = deepcopy(net.body).requires_grad_(False)
    trainer = torch.optim.AdamW(net.parameters(), lr=0.002, weight_decay=0.02)
    idx = mask.nonzero().flatten()
    for epoch in range(epochs):
        for ids in idx[torch.randperm(len(idx))].split(256):
            z = net.body(x[ids])
            loss = F.binary_cross_entropy_with_logits(net.value(z).squeeze(1), y[ids])
            if weight:
                for j, predictor in enumerate(net.predictors):
                    dest = links[ids, j]
                    ok = dest >= 0
                    if ok.any():
                        if not mask[dest[ok]].all():
                            raise ValueError("future outside training split")
                        target = teacher(x[dest[ok]])
                        loss += (
                            weight
                            * (1 - F.cosine_similarity(predictor(z[ok]), target)).mean()
                        )
            trainer.zero_grad()
            loss.backward()
            nn.utils.clip_grad_norm_(net.parameters(), 2.0)
            trainer.step()
            with torch.no_grad():
                for t, v in zip(teacher.parameters(), net.body.parameters()):
                    t.lerp_(v, 0.025)
    return net.eval().requires_grad_(False)


def train(out, count, epochs):
    torch.set_num_threads(1)
    data = collect(count)
    x, y, groups, links = data
    hold = groups % 5 == 0
    report = dict(
        teacher_shards=count,
        states=len(x),
        validation=int(hold.sum()),
        pairs_linked=(links >= 0).sum(0).tolist(),
        models={},
    )
    state = dict(width=x.shape[1], teacher=digest("v115.json"), schema=1, models=[])
    for name, weight in (("scalar", 0.0), ("jepa", 0.4)):
        pred = torch.stack(
            [
                fit(data, ~hold, seed, weight, epochs)(x[hold]).sigmoid()
                for seed in (511, 512)
            ]
        ).mean(0)
        report["models"][name] = dict(
            brier=float(((pred - y[hold]) ** 2).mean()),
            accuracy=float(((pred > 0.5) == (y[hold] > 0.5)).float().mean()),
        )
        for seed in (511, 512):
            state["models"].append(
                fit(data, torch.ones_like(hold), seed, weight, epochs).state_dict()
            )
    ck = out / "position.pt"
    torch.save(state, ck)
    report["sha256"] = digest(ck)
    (out / "position.json").write_text(json.dumps(report, indent=2) + "\n")
    print(report)


class Rater:
    transform = staticmethod(positions)

    def __init__(self, path, model="both"):
        state = torch.load(path, map_location="cpu", weights_only=True)
        if state["teacher"] != digest("v115.json") or state["schema"] != 1:
            raise ValueError("wrong position model")
        self.nets = []
        for i, params in enumerate(state["models"]):
            if model != "both" and model != ("scalar" if i < 2 else "jepa"):
                continue
            net = Position(state["width"])
            net.load_state_dict(params)
            self.nets.append(net.eval())

    @torch.inference_mode()
    def values(self, states, seat):
        ids = []
        values = np.zeros(len(states))
        for i, row in enumerate(states):
            if "truth" in row or "error" in row:
                raise ValueError("invalid branch")
            if "winner" in row:
                values[i] = points(row["winner"], seat)
            elif row["actor"] == seat:
                ids.append(i)
            else:
                raise ValueError("wrong perspective")
        if ids:
            x = self.transform([bytes.fromhex(states[i]["x"]) for i in ids])
            if isinstance(x, np.ndarray):
                x = torch.from_numpy(x)
            values[ids] = (
                torch.stack([net(x).sigmoid() for net in self.nets]).mean(0).numpy()
            )
        return values


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("out", type=Path)
    p.add_argument("--count", type=int, default=192)
    p.add_argument("--epochs", type=int, default=12)
    train(**vars(p.parse_args()))
