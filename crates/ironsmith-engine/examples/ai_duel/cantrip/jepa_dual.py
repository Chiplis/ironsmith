"""Evaluate both seats of the same sampled game with an antisymmetric score."""

import argparse
from copy import deepcopy
import gzip
import json
from pathlib import Path

import numpy as np
import torch
from torch import nn
from torch.nn import functional as F

from jepa_advantage import points
from jepa_features import digest
from jepa_position import positions
from volume import draws


def paired_turns(count):
    """Pair the last two perspectives on a turn only if public resources agree."""
    pairs = draws()
    raw, labels, groups, turns, seeds = [], [], [], [], set()
    for j in range(count):
        with gzip.open(f"teacher/{j:04}.json.gz") as f:
            games = json.load(f)
        for game in games:
            group = j % len(pairs)
            if tuple(game["pair"]) != pairs[group] or game["seed"] in seeds:
                raise ValueError("invalid training game")
            seeds.add(game["seed"])
            if game["error"] or "winner" not in game:
                continue
            last = {(r["turn"], r["actor"]): r["x"] for r in game["rows"]}
            for t, seat in last:
                if seat != 0 or (t, 1) not in last:
                    continue
                raw.extend(bytes.fromhex(last[t, s]) for s in [0, 1])
                labels.append(points(game["winner"], 0))
                groups.append(group)
                turns.append((game["seed"], t))
    x = np.concatenate(
        [positions(raw[i : i + 128]) for i in range(0, len(raw), 128)]
    ).reshape(len(labels), 2, -1)
    # positions() concatenates both sides, their difference, nine private
    # features and two sets of four racing features. Compare the public part
    # exactly to exclude any turn where one player observed a later change.
    width = (x.shape[2] - 17) // 3
    if 3 * width + 17 != x.shape[2]:
        raise ValueError("unknown feature schema")
    keep = (x[:, :, :width] == x[:, ::-1, width : 2 * width]).all(axis=(1, 2))
    keys = [k for k, ok in zip(turns, keep) if ok]
    index = {key: i for i, key in enumerate(keys)}
    links = [[index.get((seed, t + d), -1) for d in (2, 4)] for seed, t in keys]
    return (
        torch.from_numpy(x[keep]),
        torch.tensor(labels, dtype=torch.float32)[keep],
        torch.tensor(groups)[keep],
        torch.tensor(links, dtype=torch.long),
    )


class Opposed(nn.Module):
    def __init__(self, width):
        super().__init__()
        self.encoder = nn.Sequential(
            nn.Linear(width, 64), nn.SiLU(), nn.Linear(64, 32), nn.LayerNorm(32)
        )
        self.outcome = nn.Sequential(nn.Linear(64, 32), nn.SiLU(), nn.Linear(32, 1))
        self.predictors = nn.ModuleList(
            [
                nn.Sequential(nn.Linear(64, 48), nn.SiLU(), nn.Linear(48, 32))
                for _ in (2, 4)
            ]
        )

    def joint(self, x):
        z = self.encoder(x)
        return torch.cat((z, z.flip(1)), dim=-1)

    def logits(self, u):
        y = self.outcome(u).squeeze(-1)
        return y[:, 0] - y[:, 1]

    def forward(self, x):
        return self.logits(self.joint(x))


def fit(data, mask, seed, weight, epochs):
    x, y, groups, links = data
    torch.manual_seed(seed)
    net = Opposed(x.size(-1))
    moving = deepcopy(net.encoder).requires_grad_(False)
    opt = torch.optim.AdamW(net.parameters(), lr=0.002, weight_decay=0.02)
    idx = mask.nonzero().flatten()
    for _ in range(epochs):
        for ids in idx[torch.randperm(len(idx))].split(128):
            joint = net.joint(x[ids])
            loss = F.binary_cross_entropy_with_logits(net.logits(joint), y[ids])
            for k, head in enumerate(net.predictors):
                dst = links[ids, k]
                valid = (dst >= 0) & mask[dst]
                if weight and valid.any():
                    with torch.no_grad():
                        target = moving(x[dst[valid]])
                    loss = (
                        loss
                        + weight
                        * (
                            1 - F.cosine_similarity(head(joint[valid]), target, dim=2)
                        ).mean()
                    )
            opt.zero_grad()
            loss.backward()
            nn.utils.clip_grad_norm_(net.parameters(), 2.0)
            opt.step()
            with torch.no_grad():
                for t, v in zip(moving.parameters(), net.encoder.parameters()):
                    t.lerp_(v, 0.025)
    return net.eval().requires_grad_(False)


def train(out, count=192, epochs=12):
    torch.set_num_threads(1)
    data = paired_turns(count)
    x, y, g, links = data
    hold = g % 5 == 0
    report = dict(
        shards=count,
        turns=len(x),
        validation=int(hold.sum()),
        links=(links >= 0).sum(0).tolist(),
    )
    state = dict(schema=1, teacher=digest("v115.json"), width=x.size(-1), models=[])
    from jepa_position import fit as fit_control

    flat = (
        x.flatten(0, 1),
        torch.stack([y, 1 - y], 1).flatten(),
        g.repeat_interleave(2),
        torch.full((2 * len(g), 2), -1),
    )

    def metrics(p):
        if p.shape != y[hold].shape:
            raise ValueError("unpaired predictions")
        return dict(
            brier=float(((p - y[hold]) ** 2).mean()),
            accuracy=float(((p > 0.5) == (y[hold] > 0.5)).float().mean()),
        )

    single = torch.stack(
        [
            fit_control(flat, (~hold).repeat_interleave(2), seed, 0.0, epochs)(
                x[hold].flatten(0, 1)
            )
            .reshape(-1, 2)
            .sigmoid()
            for seed in (511, 512)
        ]
    ).mean(0)
    report["first"] = metrics(single[:, 0])
    report["second"] = metrics(1 - single[:, 1])
    report["independent"] = metrics(0.5 * (single[:, 0] + 1 - single[:, 1]))
    for name, weight in [("opposed", 0.0), ("predictive", 0.4)]:
        p = torch.stack(
            [
                fit(data, ~hold, seed, weight, epochs)(x[hold]).sigmoid()
                for seed in (511, 512)
            ]
        ).mean(0)
        report[name] = metrics(p)
        for seed in (511, 512):
            state["models"].append(
                fit(data, torch.ones_like(hold), seed, weight, epochs).state_dict()
            )
    path = out / "dual.pt"
    torch.save(state, path)
    report["sha256"] = digest(path)
    (out / "dual.json").write_text(json.dumps(report, indent=2) + "\n")
    print(report)


class DualRater:
    transform = staticmethod(positions)

    def __init__(self, path):
        checkpoint = torch.load(path, map_location="cpu", weights_only=True)
        if (
            checkpoint["schema"] != 1
            or checkpoint["teacher"] != digest("v115.json")
            or len(checkpoint["models"]) != 4
        ):
            raise ValueError("wrong paired model")
        self.nets = []
        for params in checkpoint["models"]:
            net = Opposed(checkpoint["width"])
            net.load_state_dict(params)
            self.nets.append(net.eval())

    @staticmethod
    def inputs(states, seat):
        raw, idx, ends = [], [], {}
        for i, s in enumerate(states):
            if "error" in s or "truth" in s or "node" in s and s["node"] == 0:
                raise ValueError("requires sampled forecast")
            if "winner" in s:
                ends[i] = points(s["winner"], seat)
                continue
            other = s.get("sampled_opponent", {})
            if (
                s.get("actor") != seat
                or other.get("actor") != 1 - seat
                or "truth" in other
                or other.get("turn") != s["turn"]
                or "node" in other
            ):
                raise ValueError("invalid simulated pair")
            idx.append(i)
            raw.extend([bytes.fromhex(s["x"]), bytes.fromhex(other["x"])])
        return raw, idx, ends

    @torch.inference_mode()
    def values(self, states, seat):
        raw, idx, ends = self.inputs(states, seat)
        result = np.zeros(len(states))
        for i, value in ends.items():
            result[i] = value
        if idx:
            x = torch.from_numpy(self.transform(raw)).reshape(len(idx), 2, -1)
            result[idx] = (
                torch.stack([net(x).sigmoid() for net in self.nets]).mean(0).numpy()
            )
        return result


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("out", type=Path)
    p.add_argument("--count", type=int, default=192)
    p.add_argument("--epochs", type=int, default=12)
    train(**vars(p.parse_args()))
