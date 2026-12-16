"""Train a small single-head Transformer and distill root search distributions."""

import argparse
import json
from pathlib import Path
import random

import torch
from torch import nn
from torch.nn import functional as F
from torch.nn.utils.rnn import pad_sequence

from roadmap import read


class Value(nn.Module):
    def __init__(self):
        super().__init__()
        self.embed = nn.Linear(64, 16)
        self.qkv = nn.Linear(16, 48)
        self.ff = nn.Linear(16, 16)
        self.head = nn.Linear(64, 16)
        self.out = nn.Linear(16, 1)

    def forward(self, global_, tokens, mask):
        h = self.embed(tokens).relu()
        q, k, v = self.qkv(h).chunk(3, -1)
        scores = (q @ k.transpose(1, 2)) / 4
        context = scores.masked_fill(~mask[:, None, :], -torch.inf).softmax(-1) @ v
        pooled = ((h + self.ff(context)).relu() * mask[:, :, None]).sum(1) / mask.sum(
            1, keepdim=True
        )
        return self.out(self.head(torch.cat([global_, pooled], 1)).relu()).flatten()


def pack(rows):
    globals_, tokens = zip(*rows)
    cards = pad_sequence(
        [torch.tensor(x, dtype=torch.float32) for x in tokens], batch_first=True
    )
    mask = (
        torch.arange(cards.shape[1])[None, :]
        < torch.tensor([len(x) for x in tokens])[:, None]
    )
    return torch.tensor(globals_, dtype=torch.float32), cards, mask


def policy(n):
    return nn.Sequential(nn.Linear(n, 24), nn.ReLU(), nn.Linear(24, 1))


def export(net):
    return [
        [layer.weight.detach().tolist(), layer.bias.detach().tolist()]
        for layer in net.children()
        if isinstance(layer, nn.Linear)
    ]


def distill(entry, version):
    visits = torch.tensor(entry["visits"], dtype=torch.float32)
    if visits.numel() != len(entry["rows"]) or not (visits > 0).all():
        raise ValueError("missing root actions")
    target = visits / visits.sum()
    if version < 24:
        return target, 1.0
    # In short searches the prior gets most visits even if another
    # candidate has a better mean. Retain the full uncertainty distribution.
    values = torch.tensor(entry["values"], dtype=torch.float32)
    if values.shape != visits.shape or not ((values >= 0) & (values <= 1)).all():
        raise ValueError("invalid root values")
    improved = (values / 0.08).softmax(0)
    return 0.5 * (target + improved), 1.0 + min(
        1.0, max(0.0, float(values.max() - values[0])) * 5
    )


def fit(args):
    torch.manual_seed(args.seed)
    torch.set_num_threads(2)
    random.seed(args.seed)
    games = sorted(
        read(args.files, True), key=lambda x: (x["seed"], x["mode"], x["seat"])
    )
    # Keep both branches of a fork in the same split.
    seeds = sorted(set(r["seed"] for r in games))
    random.shuffle(seeds)
    if len(seeds) < 4:
        raise ValueError("need at least four independent deals")
    val = set(seeds[: max(1, len(seeds) // 5)])
    data = [[], []]
    lessons = []
    # Smoothed observed versus expected odds of retaining an affordable
    # instant for three mana bands and two hand-size bands.
    retention = [[2.0, 8.0, 2.0, 8.0] for _ in range(6)]
    for r in games:
        held = r["seed"] in val
        fork = next((c["fork"] for c in r["choices"] if "fork" in c), None)
        for turn, actor, pos in r["positions"]:
            if r["mode"] == "positions-alt" and (fork is None or turn <= fork):
                continue
            label = 0.5 if r["winner"] is None else float(r["winner"] == actor)
            data[held].append((pos, label))
        if not held:
            for choice in r["choices"]:
                if "retention" not in choice:
                    continue
                k, actual, hand, n, total = choice["retention"]
                expected = hand * n / total
                retention[k] = [
                    x + y
                    for x, y in zip(
                        retention[k], [actual, hand - actual, expected, hand - expected]
                    )
                ]
            lessons.extend(
                c for c in r["choices"] if "visits" in c and sum(c["visits"]) > 0
            )
    if not all(data):
        raise ValueError("empty training or validation partition")
    print(
        "games, independent seeds, positions, search targets",
        len(games),
        len(seeds),
        list(map(len, data)),
        len(lessons),
    )
    net = Value()
    optim = torch.optim.AdamW(net.parameters(), lr=0.003, weight_decay=0.02)

    def batches(samples):
        for i in range(0, len(samples), 48):
            positions, targets = zip(*samples[i : i + 48])
            yield pack(positions), torch.tensor(targets)

    def loss(samples):
        return sum(
            F.binary_cross_entropy_with_logits(net(*x), y, reduction="sum").item()
            for x, y in batches(samples)
        ) / len(samples)

    best = float("inf")
    for epoch in range(args.epochs):
        random.shuffle(data[0])
        for x, y in batches(data[0]):
            optim.zero_grad()
            F.binary_cross_entropy_with_logits(net(*x), y).backward()
            nn.utils.clip_grad_norm_(net.parameters(), 1.0)
            optim.step()
        with torch.no_grad():
            score = loss(data[1])
            if score < best:
                best = score
                weights = export(net)
                sample = [p for p, _ in data[0][:2]]
                checks = list(zip(sample, net(*pack(sample)).tolist()))
    print("best validation log loss", best)
    model = json.loads(args.baseline.read_text())
    extras = dict(
        schema="ironsmith-planner-v1",
        value=weights,
        checks=checks,
        retention=[max(0.25, min(4.0, a * d / (b * c))) for a, b, c, d in retention],
        version=args.version,
        simulations=args.simulations,
    )
    if args.version >= 23:
        if not lessons:
            raise ValueError("need teacher decisions")
        student = policy(160)
        optim = torch.optim.AdamW(student.parameters(), lr=0.002, weight_decay=0.02)
        for _ in range(24):
            random.shuffle(lessons)
            for i in range(0, len(lessons), 32):
                losses = []
                for entry in lessons[i : i + 32]:
                    logits = student(
                        torch.tensor(entry["rows"], dtype=torch.float32)
                    ).flatten()
                    target, importance = distill(entry, args.version)
                    losses.append(-importance * (target * logits.log_softmax(0)).sum())
                optim.zero_grad()
                torch.stack(losses).mean().backward()
                optim.step()
        extras["student"] = export(student)
        row = lessons[0]["rows"][0]
        extras["student_check"] = [
            row,
            student(torch.tensor(row, dtype=torch.float32)).item(),
        ]
    model["planner"] = extras
    with args.output.open("x") as f:
        json.dump(model, f, allow_nan=False, separators=(",", ":"))


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("baseline", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("files", type=Path, nargs="+")
    p.add_argument("--version", type=int, choices=range(19, 25), default=19)
    p.add_argument("--seed", type=int, default=1924)
    p.add_argument("--epochs", type=int, default=18)
    p.add_argument("--simulations", type=int, default=4)
    fit(p.parse_args())
