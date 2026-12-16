"""Distill repeated, two-world native search into the existing fast actors."""

import argparse
from collections import Counter, defaultdict
from copy import deepcopy
import json
import math
from pathlib import Path

import torch
from torch.nn import functional as F
from run_catalog import matchups
from train_strategy import models, margin, tensor, CARD, ATTACK, export

EPS = 0.012
STEPS = (0, 8, 24, 48)
KINDS = ("priority", "attack")


def check_label(lesson):
    scores = lesson["scores"]
    if len(scores) != 2 or any(
        len(v) != 4 or not all(0 <= p <= 1 for p in v) for v in scores
    ):
        raise ValueError("expected two worlds with four probabilities each")
    means = [(a + b) / 2 for a, b in zip(*scores)]
    values = [max(means[i], means[i + 2]) for i in range(2)]
    delta = values[1] - values[0]
    if (
        len(lesson["values"]) != 2
        or any(
            not math.isclose(v, w, abs_tol=2e-6)
            for v, w in zip(values, lesson["values"])
        )
        or lesson["chosen"] not in (0, 1)
        or (abs(delta - EPS) > 2e-6 and lesson["chosen"] != (delta > EPS))
    ):
        raise ValueError("inconsistent expert label")
    return delta, int(means[1] - means[0] > EPS)


def prepare(data, rounds):
    decks = data["decks"]
    tune = {
        i
        for f in {d["format"] for d in decks}
        for i in [
            j for j, d in enumerate(decks) if d["format"] == f and d["split"] == "train"
        ][-4:]
    }
    records = []
    reports = []
    for r, games in enumerate(rounds):
        pairs = dict(matchups(data, "train", r))
        if not games or len(games) % len(pairs):
            raise ValueError("incomplete round")
        deals = len(games) // len(pairs)
        if deals > 100 or len(pairs) > 100:
            raise ValueError("overlapping seed blocks")
        wanted = {
            17000000 + 10000 * r + 100 * n + j: pair
            for n, pair in pairs.items()
            for j in range(deals)
        }
        counts = Counter()
        formats = defaultdict(Counter)
        skips = Counter()
        for g in sorted(games, key=lambda g: g["seed"]):
            if (
                wanted.pop(g["seed"], None) != g["pair"]
                or g["seat"] != 2
                or g["probe"] != 0
            ):
                raise ValueError("duplicate or unexpected training deal")
            counts["deals"] += 1
            if g["error"]:
                counts["errors"] += 1
                continue
            i, j = g["pair"]
            if (i in tune) != (j in tune):
                raise ValueError("mixed tuning pair")
            counts["stopped"] += int(bool(g["stopped"]))
            skips.update(g["skips"])
            fmt = formats[decks[i]["format"]]
            fmt["deals"] += 1
            for lesson in g["lessons"]:
                m = lesson["menu"]
                if m["alt"] or m["kind"] not in KINDS or m["p"] not in (0, 1):
                    raise ValueError("invalid root")
                delta, short = check_label(lesson)
                for group in (counts, fmt):
                    group[m["kind"]] += 1
                    group["changed"] += lesson["chosen"]
                    group["follow_changed_pick"] += int(short != lesson["chosen"])
                    group["informative"] += int(abs(delta) > EPS)
                    group["terminal"] += lesson["terminal"]
                    group["follow"] += lesson["follow"]
                records.append((i in tune, m, delta))
        reports.append(dict(counts, formats=formats, skips=skips))
    return records, reports


def batch(records, split):
    out = {}
    for kind in KINDS:
        selected = [
            (m, d)
            for held, m, d in records
            if m["kind"] == kind and (split is None or held == split)
        ]
        if not selected:
            raise ValueError("missing " + kind + " decisions")
        menus, deltas = zip(*selected)
        x = tensor([m["rows"] for m in menus])
        post = (
            tensor([m["projected"] for m in menus])[:, :, :44]
            if kind == "attack"
            else None
        )
        out[kind] = (x, tensor(deltas), None, None, post)
    return out


def loss(z, d):
    weights = d.abs() * (d.abs() > EPS)
    return (F.softplus(-z * d.sign()) * weights).sum() / weights.sum().clamp_min(1e-8)


@torch.no_grad()
def metrics(net, b, k):
    z = margin(net, b, k)
    d = b[k][1]
    ok = d.abs() > EPS
    wrong = (z > 0) != (d > 0)
    return dict(
        examples=len(z),
        informative=int(ok.sum()),
        loss=float(loss(z, d)),
        agreement=float((ok & ~wrong).sum() / ok.sum().clamp_min(1)),
        mean_regret=float((d.abs() * wrong * ok).mean()),
    )


def fit(initial, b, epochs, valid=None):
    net = models(initial)
    net["value"].requires_grad_(False)
    results = {}
    for k in KINDS:
        opt = torch.optim.AdamW(
            net[k].parameters(), lr=0.0015 if k == "priority" else 0.002
        )
        anchor = margin(net, b, k).detach()
        results[k] = {}
        for epoch in range(epochs[k] + 1):
            if valid is not None and epoch in STEPS:
                results[k][epoch] = metrics(net, valid, k)
            if epoch == epochs[k]:
                break
            z = margin(net, b, k)
            objective = loss(z, b[k][1]) + 0.12 * F.smooth_l1_loss(z, anchor)
            opt.zero_grad(set_to_none=True)
            objective.backward()
            torch.nn.utils.clip_grad_norm_(net[k].parameters(), 2.0)
            opt.step()
    return net, results


def train(data, initial, rounds):
    torch.manual_seed(17)
    torch.set_num_threads(1)
    prior = initial.get("expert_iteration", {})
    if len(rounds) != prior.get("round", 0) + 1:
        raise ValueError("expected previous student and cumulative rounds")
    records, summary = prepare(data, rounds)
    if prior.get("search", []) != summary[:-1]:
        raise ValueError("previous round mismatch")
    _, valid = fit(
        initial,
        batch(records, False),
        dict.fromkeys(KINDS, max(STEPS)),
        batch(records, True),
    )
    chosen = {k: min(STEPS, key=lambda e: valid[k][e]["loss"]) for k in KINDS}
    full = batch(records, None)
    net, _ = fit(initial, full, chosen)
    out = deepcopy(initial)
    for k, h, schema in [
        ("priority", out["card_priority"], CARD),
        ("attack", out["combat"]["planner"], ATTACK),
    ]:
        if chosen[k]:
            h.update(export(net[k], full[k][0][:, 0], schema, {"epochs": chosen[k]}))
    out["expert_iteration"] = dict(
        round=len(rounds), search=summary, tuning=valid, epochs=chosen
    )
    return out


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for arg in ("decks", "initial", "output"):
        p.add_argument(arg, type=Path)
    p.add_argument("rounds", type=Path, nargs="+")
    args = p.parse_args()
    model = train(
        json.loads(args.decks.read_text()),
        json.loads(args.initial.read_text()),
        [
            [json.loads(l) for l in path.read_text().splitlines()]
            for path in args.rounds
        ],
    )
    with args.output.open("x") as f:
        json.dump(model, f, allow_nan=False, separators=(",", ":"))
    print(json.dumps(model["expert_iteration"]))
