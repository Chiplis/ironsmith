"""Fit a replacement prompt head from independent v14 self-play schedules."""

from collections import Counter
import argparse
import json
from pathlib import Path
import torch
import train
from train_catalog import SCHEMA, WIDTH, examples

# Choose the regularization on training formats only. A positive score
# always means the second legal candidate, even if v14 already preferred it.
CONFIGS = ("refit", "warm", "conservative")


def previous(head):
    if head["schema"] != SCHEMA:
        raise ValueError("wrong predecessor")
    net = train.make_model(None, WIDTH)
    net.load_state_dict(
        {
            "0.weight": torch.tensor(head["input"], dtype=torch.float32),
            "0.bias": torch.tensor(head["bias"], dtype=torch.float32),
            "2.weight": torch.tensor([head["output"]], dtype=torch.float32),
        }
    )
    return net


def fit(head, rows, config):
    torch.manual_seed(150)
    net = train.make_model(None, WIDTH) if config == "refit" else previous(head)
    x = torch.tensor([row[2] for row in rows], dtype=torch.float32)
    y = torch.tensor([row[3] for row in rows], dtype=torch.float32)
    first = torch.tensor([row[4] for row in rows], dtype=torch.bool)
    # With no measured difference prefer to retain the previous behavior.
    target = torch.where(y == 0, torch.where(first, 0.2, -0.2), torch.sign(y))
    weights = torch.where(
        y == 0, 0.14, torch.where(y.abs() >= 0.5, 2.0, 0.35 + y.abs())
    )
    learning_rate = {"refit": 0.008, "warm": 0.004, "conservative": 0.001}[config]
    optimizer = torch.optim.AdamW(net.parameters(), lr=learning_rate, weight_decay=0.04)
    for _ in range(50):
        loss = ((net(x).flatten() - target).square() * weights).mean()
        optimizer.zero_grad()
        loss.backward()
        optimizer.step()
    return net


def evaluate(head, rows, formats):
    scores = {c: Counter() for c in ["v14", *CONFIGS]}
    for fmt in sorted(set(formats.values())):
        train_rows = [r for r in rows if formats[r[0]] != fmt]
        counts = Counter(r[1] for r in train_rows if r[3])
        allowed = {k for k, n in counts.items() if n >= 4}
        train_rows = [r for r in train_rows if r[1] in allowed]
        check = [r for r in rows if formats[r[0]] == fmt and r[3]]
        if not check or not train_rows:
            continue
        x = torch.tensor([r[2] for r in check], dtype=torch.float32)
        for config, totals in scores.items():
            if config != "v14":
                net = fit(head, train_rows, config)
                with torch.no_grad():
                    pred = (net(x).flatten() > 0).tolist()
            for i, (_, kind, _, delta, old) in enumerate(check):
                alt = old if config == "v14" else kind in allowed and pred[i]
                terminal = abs(delta) >= 0.5
                group = "terminal" if terminal else "material"
                correct = int(alt == (delta > 0))
                totals[group] += 1
                totals[group + "_correct"] += correct
                totals["total"] += 1
                totals["correct"] += correct
                totals["weighted"] += correct * (2 if terminal else 1)
    return scores


def build(data, games, base):
    torch.set_num_threads(1)
    decks = data["decks"]
    raw, report = examples(decks, games)
    bases = {g["seed"]: g for g in games if not g["probe"]}
    formats = {seed: decks[g["pair"][0]]["format"] for seed, g in bases.items()}
    if len(set(formats.values())) < 2:
        raise ValueError("need independent training formats")
    head = base["prompts"]
    old = previous(head)
    choices = {}
    for seed, g in bases.items():
        if g["error"]:
            continue
        if not g["menus"]:
            continue
        x = torch.tensor([m["row"] for m in g["menus"]], dtype=torch.float32)
        with torch.no_grad():
            preds = (old(x).flatten() > 0).tolist()
        for menu, second in zip(g["menus"], preds, strict=True):
            if menu["alt"] != (menu["kind"] in head["kinds"] and second):
                raise ValueError(f"unexpected v14 answer at seed {seed}")
            choices[(seed, tuple(menu["row"]))] = menu["alt"]
    rows = [(*r, choices[r[0], tuple(r[2])]) for r in raw]
    counts = Counter(r[1] for r in rows if r[3])
    kinds = sorted(k for k, n in counts.items() if n >= 4)
    scores = evaluate(head, rows, formats)
    selected = max(CONFIGS, key=lambda c: scores[c]["weighted"])
    fit_rows = [r for r in rows if r[1] in kinds]
    net = fit(head, fit_rows, selected)
    report.update(
        fitted=len(fit_rows),
        by_kind=counts,
        by_format=Counter(formats[r[0]] for r in rows),
        selection=scores,
        selected=selected,
        seed=150,
        epochs=50,
    )
    probes = torch.tensor([r[2] for r in fit_rows[:24]], dtype=torch.float32)
    exported = train.export_weights(net, probes, SCHEMA, report)
    exported["kinds"] = kinds
    return dict(base, prompts=exported)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    for k in ["decks", "predecessor", "output"]:
        cli.add_argument(k, type=Path)
    cli.add_argument("traces", nargs="+", type=Path)
    args = cli.parse_args()
    games = [
        json.loads(l) for path in args.traces for l in path.read_text().splitlines()
    ]
    model = build(
        json.loads(args.decks.read_text()),
        games,
        json.loads(args.predecessor.read_text()),
    )
    with args.output.open("x") as f:
        json.dump(model, f, allow_nan=False, separators=(",", ":"))
    print(json.dumps(model["prompts"]["training"]))
