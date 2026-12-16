"""Fit a shared binary advantage model for consecutive defensive decisions."""

import argparse
import json
from collections import Counter
from pathlib import Path

import torch
from torch import nn
from torch.nn import functional as F


def load(path):
    return [json.loads(line) for line in path.read_text().splitlines()]


def validate(lines):
    if [l["branch"] for l in lines] not in ([0], [0, 1, 2, 3]):
        raise ValueError("incomplete tree")
    if bool(lines[0]["decisions"]) != (len(lines) == 4):
        raise ValueError("inconsistent root")
    prefixes = {}
    for line in lines:
        mask = line["branch"]
        decisions = line["decisions"]
        if len(decisions) > 2 or line["win"] not in (0, 0.5, 1):
            raise ValueError("invalid outcome")
        for i, d in enumerate(decisions):
            x = d["x"]
            k = d["kind"]
            if (
                k not in range(3)
                or len(x) != 64
                or x[:3] != [int(j == k) for j in range(3)]
                or not all(-8 <= v <= 8 for v in x)
                or d["flip"] != bool(mask & (1 << i))
                or (i == 1 and d["turn"] < decisions[0]["turn"])
            ):
                raise ValueError("invalid sequence")
            key = (i, mask % (1 << i))
            obs = (x, d["turn"])
            if prefixes.setdefault(key, obs) != obs:
                raise ValueError("prefix mismatch")
        if len(lines) == 4 and not decisions:
            raise ValueError("missing decision")
    if len(lines) == 4:
        for j in range(2):
            left, right = lines[j], lines[j + 2]
            if len(left["decisions"]) != len(right["decisions"]) or (
                len(left["decisions"]) < 2
                and (left["win"], left["turn"]) != (right["win"], right["turn"])
            ):
                raise ValueError("non-reproducible continuation")


def data(files, games):
    seen = set()
    groups = {"fit": [], "calibration": [], "real": []}
    counts = Counter()

    def add(seed, lines, part):
        if seed in seen:
            raise ValueError("duplicate deal")
        seen.add(seed)
        validate(lines)
        counts[part + "_deals"] += 1
        counts[part + "_games"] += len(lines)
        if len(lines) < 4:
            return
        w = [l["win"] for l in lines]
        counts[part + "_trees"] += 1
        counts[part + "_consequential"] += int(max(w) != min(w))
        counts[part + "_both_required"] += int(w[3] > max(w[:3]))
        counts[part + "_two_steps"] += int(any(len(l["decisions"]) == 2 for l in lines))
        groups[part].append(lines)

    for f in files:
        for row in load(f):
            seed = row["seed"]
            add(seed, row["lines"], "fit" if (seed // 4) % 6 else "calibration")
    for f in games:
        rows = load(f)
        if any(
            (r["seat"], r["seed"], r["pair"])
            != (rows[0]["seat"], rows[0]["seed"], rows[0]["pair"])
            for r in rows
        ):
            raise ValueError("mismatched constructed deal")
        if any(r["error"] or r["winner"] not in (0, 1) for r in rows):
            counts["excluded_incomplete"] += 1
            continue
        for r in rows:
            r["win"] = int(r["winner"] == r["seat"])
        add(rows[0]["seed"], rows, "real")
    return groups, dict(counts)


def examples(lines):
    # Advantage of the first action with a policy that sometimes finds
    # the best continuation. An action cannot benefit from the opponent
    # changing the hidden deal. Compare siblings only under the same prefix.
    w = [r["win"] for r in lines]

    def q(b):
        return 0.35 * w[b] + 0.65 * max(w[b], w[b + 2])

    yield lines[0]["decisions"][0], q(1) - q(0)
    for b in range(2):
        if len(lines[b]["decisions"]) == 2:
            yield lines[b]["decisions"][1], w[b + 2] - w[b]


def fit(groups):
    data = [
        (d, y, p)
        for p in ["fit", "real"]
        for lines in groups[p]
        for d, y in examples(lines)
    ]
    x = torch.tensor([d["x"] for d, _, _ in data], dtype=torch.float)
    advantage = torch.tensor([y for _, y, _ in data], dtype=torch.float)
    # Keep neutral positions as a weak preference for the incumbent.
    w = torch.tensor([3.0 if p == "real" else 1.0 for _, _, p in data]) * torch.where(
        advantage == 0, 0.012, advantage.abs()
    )
    target = (advantage > 0).float()
    model = nn.Sequential(nn.Linear(64, 32), nn.ReLU(), nn.Linear(32, 1, bias=False))
    opt = torch.optim.AdamW(model.parameters(), lr=0.003, weight_decay=0.02)
    for _ in range(40):
        for idx in torch.randperm(len(x)).split(384):
            loss = (
                F.binary_cross_entropy_with_logits(
                    model(x[idx]).flatten(), target[idx], weight=w[idx], reduction="sum"
                )
                / w[idx].sum()
            )
            opt.zero_grad()
            loss.backward()
            opt.step()
    summary = []
    for k in range(3):
        subset = [y for d, y, _ in data if d["kind"] == k]
        summary.append(
            dict(
                n=len(subset),
                better=sum(y > 0 for y in subset),
                worse=sum(y < 0 for y in subset),
            )
        )
    return model, x, summary


@torch.no_grad()
def calibrate(model, trees, summary):
    # Score complete two-step lines. A missing second prompt cannot
    # become an intervention. Disable roles without two-sided supervision.
    scores = {}
    for lines in trees:
        for d, _ in examples(lines):
            scores[id(d)] = float(model(torch.tensor(d["x"], dtype=torch.float)).item())

    def run(margin):
        swing = gains = losses = changes = 0
        for lines in trees:

            def take(d):
                k = d["kind"]
                return (
                    min(summary[k]["better"], summary[k]["worse"]) >= 5
                    and scores[id(d)] > margin
                )

            b = int(take(lines[0]["decisions"][0]))
            plan = lines[b]["decisions"]
            if len(plan) == 2 and take(plan[1]):
                b += 2
            y = lines[b]["win"] - lines[0]["win"]
            gains += int(y > 0)
            losses += int(y < 0)
            swing += y
            changes += int(b != 0)
        return dict(
            margin=margin, swing=swing, gained=gains, lost=losses, changed=changes
        )

    grid = [run(m) for m in [0.0, 0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 2.5, 3.0, 4.0]]
    best = max(grid, key=lambda r: (r["swing"], -r["lost"], -r["changed"], r["margin"]))
    margins = [
        best["margin"] if min(r["better"], r["worse"]) >= 5 else 20.0 for r in summary
    ]
    return margins, grid


def train(base, out, files, games):
    torch.manual_seed(123)
    torch.set_num_threads(1)
    groups, report = data(files, games)
    model, x, summary = fit(groups)
    margins, grid = calibrate(model, groups["calibration"], summary)
    sample = x[:: max(1, len(x) // 32)][:32]
    net = dict(
        schema="ironsmith-defense-v1",
        margins=margins,
        input=model[0].weight.tolist(),
        bias=model[0].bias.tolist(),
        output=model[2].weight[0].tolist(),
        checks=list(zip(sample.tolist(), model(sample).flatten().tolist())),
    )
    checkpoint = json.loads(base.read_text())
    if (
        any(k in checkpoint for k in ("defense", "unified", "academy", "horizon"))
        or checkpoint["planner"].get("direct") != "agreement-v1"
    ):
        raise ValueError("expected v115")
    checkpoint["defense"] = net
    out.write_text(json.dumps(checkpoint, separators=(",", ":"), allow_nan=False))
    return dict(counts=report, training=summary, margins=margins, calibration=grid)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("base", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("files", type=Path, nargs="+")
    p.add_argument("--games", type=Path, nargs="+", required=True)
    args = p.parse_args()
    print(json.dumps(train(args.base, args.out, args.files, args.games), indent=2))
