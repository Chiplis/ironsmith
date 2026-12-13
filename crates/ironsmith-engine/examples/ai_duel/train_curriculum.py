"""Fit the mechanics scorer and evaluate its native, held-out choices."""
import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path
import statistics
import subprocess

import torch

from train import export_weights, logits, make_model, tensors

SCHEMA = "ironsmith-mechanics-v1"
LESSONS = ("multiple", "deathtouch", "trample", "combined", "alternative", "warp", "recast", "beam")


def winners(item):
    best = max(item["scores"])
    return {i for i, value in enumerate(item["scores"]) if value == best}


def validate(item):
    rows = item["rows"]
    if (item["schema"] != SCHEMA or item["lesson"] not in (*LESSONS, "flying_reach")
            or not 2 <= len(rows) == len(item["scores"]) == len(item["choices"]) <= 4
            or any(len(row) != 24 for row in rows)):
        raise ValueError("incompatible curriculum example")
    return item


def signature(item):
    # Blocker/return ordering and irrelevant life totals must not distinguish
    # otherwise identical menus across the train/test boundary.
    key = []
    for row in item["rows"]:
        r = row.copy()
        if item["lesson"] in ("warp", "recast", "beam"):
            r[1] = r[3] = 0
        if r[6] == 1:
            r[9:13] = []
        key.append(tuple(r))
    return ("multiple" if item["lesson"] == "flying_reach" else item["lesson"]), tuple(sorted(key))


def fit(data, epochs):
    torch.set_num_threads(1)
    torch.manual_seed(61)
    model = make_model(None, 24)
    opt = torch.optim.Adam(model.parameters(), lr=0.009)
    # Introduce combat first. Replay earlier lessons as new casts appear.
    for limit, rounds in [(4, epochs // 4), (5, epochs // 8), (7, epochs // 8), (8, epochs)]:
        stage = [d for d in data if d["lesson"] in (*LESSONS[:limit], "flying_reach")]
        features, mask, _, _ = tensors([(d["rows"], 0, 0) for d in stage], "cpu")
        good = torch.tensor([[i in winners(d) for i in range(mask.size(1))] for d in stage])
        for _ in range(rounds):
            for idx in torch.randperm(len(stage)).split(512):
                z = logits(model, features[idx], mask[idx])
                optimal = z.masked_fill(~good[idx], -torch.inf)
                # Maximize probability mass on the complete optimal set.
                loss = (z.logsumexp(1) - optimal.logsumexp(1)).mean()
                opt.zero_grad()
                loss.backward()
                opt.step()
    probes = features[mask][::max(1, int(mask.sum()) // 24)][:24]
    return export_weights(model, probes, SCHEMA, {"examples": len(data), "epochs": epochs, "seed": 61})


def metrics(train, test):
    # A stronger blind baseline can see the lesson and offered action names.
    def group(d):
        return d["lesson"], tuple(d["choices"])
    fixed = defaultdict(Counter)
    for d in train:
        fixed[group(d)].update(winners(d))

    def summarize(items):
        if not items:
            return {"n": 0}
        return {
            "n": len(items),
            "optimal": statistics.mean(d["pick"] in winners(d) for d in items),
            "uniform": statistics.mean(len(winners(d)) / len(d["rows"]) for d in items),
            "fixed": statistics.mean(fixed[group(d)].most_common(1)[0][0] in winners(d) for d in items),
            "avoidable_losses": sum(d["scores"][d["pick"]] == -100 and max(d["scores"]) > -100 for d in items),
            "missed_wins": sum(d["scores"][d["pick"]] != 100 and max(d["scores"]) == 100 for d in items),
            "mean_regret": statistics.mean(max(d["scores"]) - d["scores"][d["pick"]] for d in items),
            "picks": dict(Counter(d["choices"][d["pick"]] for d in items)),
        }
    meaningful = [d for d in test if len(winners(d)) < len(d["scores"])]
    report = {kind: summarize([d for d in meaningful if d["lesson"] == kind]) for kind in LESSONS}
    if any(d["lesson"] == "flying_reach" for d in test):
        report["flying_reach"] = summarize([d for d in meaningful if d["lesson"] == "flying_reach"])
    report["all"] = summarize(meaningful)
    report["all_tied"] = len(test) - len(meaningful)
    index = {(d["seed"], d["lesson"]): d for d in meaningful}
    paired = {}
    for before, after in [("multiple", "deathtouch"), ("multiple", "trample"),
                          ("deathtouch", "combined"), ("trample", "combined")]:
        cases = [(d, index[d["seed"], after]) for d in meaningful
                 if d["lesson"] == before and (d["seed"], after) in index
                 and winners(d).isdisjoint(winners(index[d["seed"], after]))]
        paired[f"{before}->{after}"] = {
            "n": len(cases),
            "both_correct": sum(a["pick"] in winners(a) and b["pick"] in winners(b) for a, b in cases),
        }
    report["keyword_flips"] = paired
    return report


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("binary", type=Path)
    ap.add_argument("data", type=Path)
    ap.add_argument("output", type=Path)
    ap.add_argument("--test-first", type=int, default=1000000)
    ap.add_argument("--test-count", type=int, default=400)
    ap.add_argument("--epochs", type=int, default=100)
    args = ap.parse_args()
    if args.epochs < 8 or args.test_count < 1:
        ap.error("need at least 8 epochs and a positive test count")
    with args.data.open() as f:
        train = [validate(json.loads(line)) for line in f]
    seeds = {d["seed"] for d in train}
    if not seeds.isdisjoint(range(args.test_first, args.test_first + args.test_count)):
        ap.error("test seeds overlap training")
    if not set(LESSONS).issubset({d["lesson"] for d in train}):
        ap.error("missing training lessons")
    weights = fit(train, args.epochs)
    args.output.write_text(json.dumps(weights))
    native = subprocess.check_output([args.binary.resolve(), "curriculum", str(args.test_count),
                                      str(args.test_first), args.output], text=True)
    if any(d["lesson"] == "flying_reach" for d in train):
        native += subprocess.check_output([args.binary.resolve(), "curriculum", "--air",
                                           str(args.test_count), str(args.test_first), args.output], text=True)
    seen = {signature(d) for d in train}
    test = []
    repeated = 0
    for line in native.splitlines():
        d = validate(json.loads(line))
        if signature(d) in seen:
            repeated += 1
            continue
        seen.add(signature(d))
        test.append(d)
    report = metrics(train, test)
    report.update({"excluded_duplicates": repeated, "first": args.test_first, "count": args.test_count})
    weights["training"]["held_out"] = report
    args.output.write_text(json.dumps(weights))
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
