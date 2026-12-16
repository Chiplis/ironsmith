"""Fit a binary prompt policy from paired native continuations on training decks."""

import argparse
from collections import Counter
import json
import math
from pathlib import Path

import torch
import train

SCHEMA = "ironsmith-prompt-delta-v1"
WIDTH = 64
KINDS = ["boolean", "options", "targets", "objects", "partition", "number"]


def outcome(game, p):
    return 0 if game["winner"] is None else (1 if game["winner"] == p else -1)


def score(base, alt, menu):
    """Wins dominate. Break ties by public board and hand counts at the next two turns."""
    p, t = menu["p"], menu["turn"]
    flip = (outcome(alt, p) - outcome(base, p)) / 2
    if flip:
        return float(flip)
    a, b = dict(base["material"]), dict(alt["material"])
    delta = [b[i] - a[i] for i in [t + 1, t + 2] if i in a and i in b]
    if not delta:
        return 0.0
    change = sum(delta) / len(delta) * (1 if p == 0 else -1)
    return max(-0.45, min(0.45, change * 0.2)) if abs(change) >= 0.1 else 0.0


def verified(base, branch):
    i = branch["probe"] - 1
    if i < 0 or i >= len(base["menus"]) or i >= len(branch["menus"]):
        return False
    menu = base["menus"][i]
    return (
        base["pair"] == branch["pair"]
        and base["seed"] == branch["seed"]
        and base["menus"][:i] == branch["menus"][:i]
        and branch["menus"][i] == dict(menu, alt=not menu["alt"])
        and [x for x in base["material"] if x[0] <= menu["turn"]]
        == [x for x in branch["material"] if x[0] <= menu["turn"]]
    )


def examples(decks, games):
    seen, bases, report, rows = set(), {}, Counter(), []
    for game in sorted(games, key=lambda g: (g["probe"], g["seed"])):
        key = (game["seed"], game["probe"])
        if (
            key in seen
            or game["seat"] != 2
            or any(i < 0 or decks[i]["split"] != "train" for i in game["pair"])
        ):
            raise ValueError("duplicate, arena game or evaluation deck in training")
        seen.add(key)
        if not game["probe"]:
            report["baseline_attempts"] += 1
            if not game["error"]:
                bases[game["seed"]] = game
            continue
        report["branch_attempts"] += 1
        if game["error"]:
            report["failed_branch"] += 1
            continue
        base = bases[game["seed"]]
        if not verified(base, game):
            report["replay_mismatch"] += 1
            continue
        m = base["menus"][game["probe"] - 1]
        x = m["row"]
        if (
            len(x) != WIDTH
            or not all(math.isfinite(v) and abs(v) <= 4 for v in x)
            or x[KINDS.index(m["kind"])] != 1
        ):
            raise ValueError("invalid prompt vector")
        # The first v14 answer can already be the second candidate.
        # Always orient a positive target toward that second candidate.
        delta = score(base, game, m) * (-1 if m["alt"] else 1)
        report["base_second"] += int(m["alt"])
        report["winner_changed"] += base["winner"] != game["winner"]
        report["verified"] += 1
        report["directional"] += delta != 0
        rows.append((game["seed"], m["kind"], x, delta))
    report["baseline_complete"] = len(bases)
    return rows, dict(report)


def fit(rows, seed):
    torch.manual_seed(seed)
    torch.set_num_threads(1)
    x = torch.tensor([r[2] for r in rows], dtype=torch.float32)
    y = torch.tensor([r[3] for r in rows], dtype=torch.float32)
    net = train.make_model(None, WIDTH)
    opt = torch.optim.AdamW(net.parameters(), lr=0.008, weight_decay=0.04)
    # Give decisive reversals more weight. An unchanged result is weak
    # evidence for preserving the previous choice, not a win for either side.
    target = torch.where(y == 0, -0.05, torch.sign(y))
    weight = torch.where(y == 0, 0.12, torch.where(y.abs() >= 0.5, 2.0, 0.45 + y.abs()))
    for _ in range(50):
        estimates = net(x).flatten()
        loss = ((estimates - target).square() * weight).mean()
        opt.zero_grad()
        loss.backward()
        opt.step()
    return net


def cross_validate(rows, formats):
    """Estimate preference accuracy with a whole format omitted on each fold."""
    scores = Counter()
    for held in sorted(set(formats.values())):
        train_rows = [r for r in rows if formats[r[0]] != held]
        counts = Counter(k for _, k, _, y in train_rows if y)
        train_rows = [r for r in train_rows if counts[r[1]] >= 4]
        if not train_rows:
            continue
        model = fit(train_rows, 140)
        with torch.no_grad():
            for seed, kind, x, y in rows:
                if formats[seed] != held or not y:
                    continue
                alt = (
                    counts[kind] >= 4
                    and model(torch.tensor(x, dtype=torch.float32)).item() > 0
                )
                for group in ["all", "terminal" if abs(y) >= 0.5 else "material"]:
                    scores[group] += 1
                    scores[group + "_default_correct"] += int(y < 0)
                    scores[group + "_network_correct"] += int(alt == (y > 0))
    return dict(scores)


def build(data, games, baseline):
    rows, report = examples(data["decks"], games)
    directional = Counter(k for _, k, _, y in rows if y)
    kinds = sorted(k for k, count in directional.items() if count >= 4)
    if not kinds:
        raise ValueError("insufficient contrastive examples")
    if all("format" in d for d in data["decks"]):
        formats = {g["seed"]: data["decks"][g["pair"][0]]["format"] for g in games}
        report["leave_one_format_out"] = cross_validate(rows, formats)
    rows = [r for r in rows if r[1] in kinds]
    net = fit(rows, 140)
    report.update(by_kind=dict(directional), fitted=len(rows), seed=140, epochs=50)
    probes = torch.tensor([r[2] for r in rows[:16]], dtype=torch.float32)
    head = train.export_weights(net, probes, SCHEMA, report)
    head["kinds"] = kinds
    if "prompts" in baseline and baseline["prompts"]["schema"] != SCHEMA:
        raise ValueError("unsupported predecessor")
    return dict(baseline, prompts=head)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for k in ["decks", "games", "baseline", "output"]:
        parser.add_argument(k, type=Path)
    args = parser.parse_args()
    model = build(
        json.loads(args.decks.read_text()),
        [json.loads(l) for l in args.games.read_text().splitlines()],
        json.loads(args.baseline.read_text()),
    )
    with args.output.open("x") as f:
        json.dump(model, f, allow_nan=False, separators=(",", ":"))
    print(model["prompts"]["kinds"], model["prompts"]["training"])
