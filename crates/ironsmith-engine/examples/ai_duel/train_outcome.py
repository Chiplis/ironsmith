"""Fit a compact reranker to paired changes in final game points."""

import argparse
from collections import Counter, defaultdict
from pathlib import Path
import json
import math
import random

import torch
from torch import nn
from outcome_games import digest
import world_labels

KINDS = ("spell", "attack", "block", "target")


def points(winner, player):
    if player not in (0, 1) or winner not in (0, 1, None):
        raise ValueError("invalid result")
    return 0.5 if winner is None else float(player == winner)


def examples(game, extra=None):
    if game["mode"] != "impact" or game["seat"] != 2 or game["probe"] != 0:
        raise ValueError("only self-play roots can supply labels")
    if game["error"] or game["discarded_plans"]:
        return
    seen = set()
    for branch in game["branches"]:
        if branch["error"]:
            continue
        probe = branch["probe"]
        if not 1 <= probe <= len(game["menus"]) or probe in seen:
            raise ValueError("invalid fork index")
        seen.add(probe)
        m = game["menus"][probe - 1]
        if m["alt"] or m["kind"] not in KINDS or len(m["row"]) != 116:
            raise ValueError("invalid root observation")
        delta = world_labels.adjusted(extra, game, branch, m, points)
        yield m["kind"], m["row"], delta


def read(paths, manifest, base, worlds=None):
    data = json.loads(manifest.read_text())
    expected = digest(manifest), digest(base)
    extra, audit = world_labels.load(worlds, *expected) if worlds else (None, None)
    seen = set()
    totals = defaultdict(Counter)
    rows = []
    failures = []
    binaries = set()
    for path in paths:
        with path.open() as stream:
            for r in map(json.loads, stream):
                h = r["hashes"]
                if (h["manifest"], h["baseline"]) != expected or h["candidate"] != h[
                    "baseline"
                ]:
                    raise ValueError("unexpected data or checkpoint")
                binaries.add(h["binary"])
                pair = tuple(sorted(r["pair"]))
                if any(
                    i < 0
                    or data["decks"][i]["split"] != "train"
                    or data["decks"][i]["format"] != r["format"]
                    for i in pair
                ):
                    raise ValueError("deck outside training pool")
                key = (pair, r["seed"])
                if key in seen:
                    raise ValueError("duplicate deal")
                seen.add(key)
                counts = totals[r["format"]]
                counts["starts"] += 1
                counts["completed"] += int(not r["error"])
                counts["attempts"] += len(r["branches"])
                for b in [r, *r["branches"]]:
                    if b["error"]:
                        failures.append([r["seed"], b["probe"], b["error"]])
                for kind, x, y in examples(r, extra):
                    counts["verified"] += 1
                    counts["gain" if y > 0 else "loss" if y < 0 else "unchanged"] += 1
                    rows.append((pair, r["seed"], kind, x, y))
    if extra:
        raise ValueError("unmatched training observations")
    if len(binaries) != 1:
        raise ValueError("mixed workers")
    if len(totals) != 8 or not all(c["verified"] for c in totals.values()):
        raise ValueError("need outcome data for all eight formats")
    rows.sort(key=lambda r: (r[0], r[1], r[2]))
    return rows, dict(
        formats=totals,
        resampling=audit,
        failures=failures,
        worker=binaries.pop(),
        baseline=expected[1],
        manifest=expected[0],
    )


def split(groups, k=5):
    # Keep every branch, seed and reverse seating of a matchup together.
    pairs = sorted(set(groups))
    if len(pairs) < k:
        raise ValueError("too few matchups")
    random.Random(2501).shuffle(pairs)
    index = {pair: i % k for i, pair in enumerate(pairs)}
    return torch.tensor([index[p] for p in groups])


def fit(x, y, seed):
    # Four independent 8-unit regressors concatenate into the engine's
    # existing 32-unit ReLU scorer. Fold normalization into the first layer.
    torch.manual_seed(seed)
    scale = x.square().mean(0).sqrt().clamp_min(0.35)
    weights = 1.0 + 9.0 * y.abs()
    models = []
    for _ in range(4):
        model = nn.Sequential(
            nn.Linear(x.shape[1], 8), nn.ReLU(), nn.Linear(8, 1, bias=False)
        )
        optim = torch.optim.AdamW(model.parameters(), lr=0.012, weight_decay=0.06)
        importance = weights * (0.5 + torch.rand_like(weights))
        z = x / scale
        for epoch in range(45):
            optim.zero_grad()
            value = model(z).flatten()
            loss = (importance * (value - y).square()).sum() / importance.sum()
            loss.backward()
            optim.step()
        models.append(model)
    w = torch.cat([m[0].weight.detach() / scale for m in models])
    b = torch.cat([m[0].bias.detach() for m in models])
    v = torch.cat([m[2].weight.detach().flatten() / len(models) for m in models])
    return w, b, v


def score(params, x):
    w, b, v = params
    return (x @ w.T + b).relu() @ v


def choose_threshold(pred, y):
    # Tune for gain on actual alternative-vs-default replays. Selecting an
    # alternative based on a single lucky rescue gives a fragile override.
    best = (0.0, 0, 100.0)
    for t in (0.02, 0.05, 0.1, 0.15, 0.2, 0.3, 0.4, 0.5):
        chosen = y[pred > t]
        n = int((chosen != 0).sum())
        if n < 3 or int((chosen > 0).sum()) < 2:
            continue
        margin = float(chosen.sum()) - 0.5 * math.sqrt(n) - 0.005 * len(chosen)
        if margin > 0:
            best = max(best, (margin, -len(chosen), t))
    return best[-1]


def train(args):
    torch.set_num_threads(1)
    rows, report = read(args.paths, args.manifest, args.base, args.worlds)
    groups, _, kinds, x, y = zip(*rows)
    x = torch.tensor(x, dtype=torch.float32)
    y = torch.tensor(y, dtype=torch.float32)
    if not torch.isfinite(x).all() or (x.abs() > 5).any():
        raise ValueError("invalid features")
    ids = split(groups)
    oof = torch.empty_like(y)
    for fold in range(5):
        val = ids == fold
        oof[val] = score(fit(x[~val], y[~val], 2500 + fold), x[val])
    report["decisions"] = {}
    thresholds = []
    for k in KINDS:
        mask = torch.tensor([n == k for n in kinds])
        t = choose_threshold(oof[mask], y[mask])
        use = mask & (oof > t)
        thresholds.append(t)
        report["decisions"][k] = dict(
            examples=int(mask.sum()),
            gain=int((y[mask] > 0).sum()),
            loss=int((y[mask] < 0).sum()),
            threshold=t,
            selected=int(use.sum()),
            rescues=int((y[use] > 0).sum()),
            regressions=int((y[use] < 0).sum()),
        )
    params = fit(x, y, 2525)
    w, b, v = params
    checks = x[torch.linspace(0, len(x) - 1, 8).long()]
    head = dict(
        schema="ironsmith-outcome-delta-v1",
        input=w.tolist(),
        bias=b.tolist(),
        output=v.tolist(),
        thresholds=thresholds,
        checks=list(zip(checks.tolist(), score(params, checks).tolist())),
    )
    data = json.loads(args.base.read_text())
    if data["planner"]["version"] != 24 or data["planner"]["simulations"] != 0:
        raise ValueError("expected v24 Fast base")
    data["impact"] = head
    data["outcome_version"] = 26 if args.worlds else 25
    if args.opening:
        data["opening"] = "london-v1"
    print(json.dumps(report["decisions"], indent=2))
    with args.output.open("x") as f:
        json.dump(data, f, separators=(",", ":"), allow_nan=False)
    with args.output.with_suffix(".report.json").open("x") as f:
        json.dump(report, f, indent=2)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    for name in ("manifest", "base", "output"):
        parser.add_argument(name, type=Path)
    parser.add_argument("paths", nargs="+", type=Path)
    parser.add_argument("--worlds", type=Path)
    parser.add_argument("--opening", action="store_true")
    train(parser.parse_args())
