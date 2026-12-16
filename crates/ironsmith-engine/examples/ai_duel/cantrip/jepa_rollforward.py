"""Estimate a game's result by forecasting successive rounds in latent space."""

import argparse
from copy import deepcopy
import json
from pathlib import Path

import numpy as np
import torch
from torch import nn
from torch.nn import functional as F

from jepa_advantage import points
from jepa_boundaries import check, schedule, MODE
from jepa_dual import DualRater
from jepa_features import digest
from jepa_race import race, rivals
from jepa_worlds import read


def dataset(root, limit=None):
    folder = root / "boundaries"
    cfg = json.loads((folder / "settings.json").read_text())
    jobs = cfg["jobs"]
    if (
        cfg["mode"] != MODE
        or jobs != schedule(len(jobs[0]["seeds"]))
        or any(digest(f) != v for f, v in cfg["files"].items())
        or cfg["actor"] != digest(root / "actor-boundary")
    ):
        raise ValueError("changed training source")
    raw, labels, folds, links, keys, parts = [], [], [], [], [], []
    for i, job in enumerate(jobs[:limit]):
        for g, seed in zip(read(folder / f"{i:04}.json.gz"), job["seeds"], strict=True):
            check(g, job, seed)
            if "winner" not in g["end"]:
                continue
            # The rows in a trajectory are the fully resolved start of each
            # next turn. Positions after terminal states are never fabricated.
            rows = g["turns"]
            index = {r["turn"]: len(labels) + j for j, r in enumerate(rows)}
            for row in rows:
                t = row["turn"]
                if t > g["end"]["turn"] or (
                    t + 2 <= g["end"]["turn"] and t + 2 not in index
                ):
                    raise ValueError("missing turn within a teacher game")
                raw.extend(bytes.fromhex(x) for x in row["x"])
                labels.append(points(g["end"]["winner"], 0))
                keys.append((i, t))
                folds.append(job["fold"])
                links.append([index.get(t + k, -1) for k in (2, 4, 6)])
            if len(raw) >= 384:
                parts.append(race(raw))
                raw.clear()
        if not i % 100:
            print("loaded", i, len(labels), flush=True)
    if raw:
        parts.append(race(raw))
    x = torch.from_numpy(np.concatenate(parts)).reshape(len(labels), 2, -1)
    y = torch.tensor(labels, dtype=torch.float32)
    return x, y, torch.tensor(folds), torch.tensor(links), rivals(keys)


class Forecast(nn.Module):
    """Exchange the two sampled seats and all predicted winners reverse."""

    def __init__(self, width, hidden=48):
        super().__init__()
        self.encoder = nn.Sequential(
            nn.Linear(width, 96), nn.SiLU(), nn.Linear(96, hidden), nn.LayerNorm(hidden)
        )
        self.head = nn.Sequential(
            nn.Linear(2 * hidden, 48), nn.SiLU(), nn.Linear(48, 2)
        )
        self.step = nn.Sequential(
            nn.Linear(2 * hidden, 96), nn.SiLU(), nn.Linear(96, hidden)
        )
        self.norm = nn.LayerNorm(hidden)

    def unfold(self, x):
        z = self.encoder(x)
        for h in range(4):
            both = torch.cat([z, z.flip(1)], dim=-1)
            head = self.head(both)
            score = head[:, 0, 0] - head[:, 1, 0]
            # Either player wins before the next round, or the game continues.
            hazard = torch.cat([head[:, :, 1], torch.zeros_like(score[:, None])], dim=1)
            yield z, score, hazard
            if h < 3:
                z = self.norm(z + self.step(both))

    @staticmethod
    def combine(steps):
        result = steps[-1][1].sigmoid()
        for _, score, hazard in reversed(steps[:-1]):
            p = hazard.softmax(-1)
            delayed = p[:, 0] + p[:, 2] * result
            result = 0.45 * score.sigmoid() + 0.55 * delayed
        return result

    def forward(self, x):
        return torch.logit(self.combine(list(self.unfold(x))), eps=1e-6)


def fit(data, mask, seed, weight, epochs):
    x, y, folds, links, other = data
    torch.manual_seed(seed)
    train = mask.nonzero().flatten()
    if (
        not len(train)
        or not mask[links[train][links[train] >= 0]].all()
        or not mask[other[train][other[train] >= 0]].all()
    ):
        raise ValueError("trajectory or pair crosses a training split")
    net = Forecast(x.shape[-1])
    target = deepcopy(net.encoder).requires_grad_(False)
    opt = torch.optim.AdamW(net.parameters(), lr=0.0016, weight_decay=0.025)
    for epoch in range(epochs):
        if epoch == epochs * 3 // 4:
            opt.param_groups[0]["lr"] *= 0.35
        for ids in train[torch.randperm(len(train))].split(256):
            steps = list(net.unfold(x[ids]))
            valid = torch.ones(len(ids), dtype=torch.bool)
            loss = 0.0
            for h, (z, score, hazard) in enumerate(steps):
                if not valid.any():
                    break
                decay = 0.64**h
                loss = loss + decay * F.binary_cross_entropy_with_logits(
                    score[valid], y[ids[valid]]
                )
                if h == 3:
                    break
                future = links[ids, h]
                done = future < 0
                end = y[ids]
                label = torch.stack([end * done, (1 - end) * done, (~done).float()], 1)
                loss = loss + 0.48 * decay * F.cross_entropy(
                    hazard[valid], label[valid]
                )
                valid = valid & ~done
                if weight and valid.any():
                    predicted = steps[h + 1][0][valid]
                    goal = target(x[future[valid]])
                    loss = (
                        loss
                        + weight
                        * decay
                        * (1 - F.cosine_similarity(predicted, goal, dim=-1)).mean()
                    )
            loss = loss + 0.5 * F.binary_cross_entropy(net.combine(steps), y[ids])
            rival = other[ids]
            different = (rival >= 0) & (y[rival] != y[ids])
            if different.any():
                # Distinguish games at the same turn on identical decklists.
                r = rival[different]
                difference = steps[0][1][different] - next(net.unfold(x[r]))[1]
                loss = loss + 0.35 * F.binary_cross_entropy_with_logits(
                    difference, y[ids[different]]
                )
            opt.zero_grad()
            loss.backward()
            nn.utils.clip_grad_norm_(net.parameters(), 2.0)
            opt.step()
            with torch.no_grad():
                for a, b in zip(target.parameters(), net.encoder.parameters()):
                    a.lerp_(b, 0.025)
    return net.eval().requires_grad_(False)


def train(root, epochs=10):
    torch.set_num_threads(1)
    data = dataset(root)
    x, y, folds, links, other = data
    inside, held = folds == 0, folds == 2
    meta = dict(
        schema=1,
        teacher=digest("v115.json"),
        names=digest("names.json"),
        texts=digest("texts.json"),
        data=digest(root / "boundaries" / "settings.json"),
        width=x.shape[-1],
    )
    report = dict(
        **meta,
        positions=len(y),
        training=int(inside.sum()),
        held_out=int(held.sum()),
        epochs=epochs,
        links=(links >= 0).sum(0).tolist(),
        metrics={},
    )
    state = dict(**meta, models={})
    for name, w in [("control", 0.0), ("jepa", 0.7)]:
        ps = []
        for seed in (631, 632):
            model = fit(data, inside, seed, w, epochs)
            pred = torch.cat([model(batch).sigmoid() for batch in x[held].split(256)])
            ps.append(pred)
        out = torch.stack(ps).mean(0)
        p = torch.zeros_like(y)
        p[held] = out
        paired = held & (other >= 0) & (y != y[other])
        report["metrics"][name] = dict(
            brier=float(((out - y[held]) ** 2).mean()),
            accuracy=float(((out > 0.5) == (y[held] > 0.5)).float().mean()),
            ordering=float(
                (((p - p[other]) * (y - y[other]))[paired] > 0).float().mean()
            ),
            comparisons=int(paired.sum()),
        )
        print(name, report["metrics"][name], flush=True)
        state["models"][name] = [
            fit(data, torch.ones_like(inside), seed, w, epochs).state_dict()
            for seed in (631, 632)
        ]
    checkpoint = root / "rollforward.pt"
    torch.save(state, checkpoint)
    report["sha256"] = digest(checkpoint)
    (root / "rollforward.json").write_text(json.dumps(report, indent=2) + "\n")
    print(report, flush=True)


class Rollforward(DualRater):
    transform = staticmethod(race)

    @torch.inference_mode()
    def hazards(self, states, seat):
        """Probabilities of winning and losing over the next two turns."""
        raw, idx, ends = self.inputs(states, seat)
        result = np.zeros((len(states), 2))
        for i, value in ends.items():
            result[i] = [value, 1 - value]
        if idx:
            x = torch.from_numpy(self.transform(raw)).reshape(len(idx), 2, -1)
            result[idx] = (
                torch.stack(
                    [next(net.unfold(x))[2].softmax(-1)[:, :2] for net in self.nets]
                )
                .mean(0)
                .numpy()
            )
        return result

    def __init__(self, path, variant="all"):
        state = torch.load(path, map_location="cpu", weights_only=True)
        if (
            state["schema"] != 1
            or state["teacher"] != digest("v115.json")
            or state["texts"] != digest("texts.json")
            or state["names"] != digest("names.json")
        ):
            raise ValueError("incompatible round model")
        self.nets = []
        for name, params in state["models"].items():
            if variant not in ("all", name):
                continue
            for p in params:
                net = Forecast(state["width"])
                net.load_state_dict(p)
                self.nets.append(net.eval())
        if not self.nets:
            raise ValueError("missing round model")


def imminent(odds):
    p = np.asarray(odds)
    if (
        p.ndim != 2
        or p.shape[0] < 2
        or p.shape[1] != 2
        or not np.isfinite(p).all()
        or (p < 0).any()
        or (p.sum(1) > 1.00001).any()
    ):
        raise ValueError("expected paired outcome probabilities")
    # Ask for more engine work when a move could change a near-term
    # result. The model does not select the move or supply its value.
    return bool(p.max() >= 0.16 and np.max(np.abs(p - p[0])) >= 0.04)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("--epochs", type=int, default=10)
    train(**vars(p.parse_args()))
