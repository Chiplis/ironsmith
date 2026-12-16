"""Fit short paired advantages on training deals only, before opening the comparison."""

import argparse
import json
from pathlib import Path

import numpy as np
from jepa_distill import (
    MODELS,
    TARGETS,
    PENALTIES,
    FOLDS,
    encode,
    training_targets,
    fit,
    predict,
    ballot,
    comparison,
)
from jepa_frontier import check, digest, load
from jepa_swing import Panel

HERE = Path(__file__).resolve().parent
SOURCES = ("jepa_distill.py", "test_jepa_distill.py", "jepa_distill_study.py")
REPORTS = (
    "swing-vectors/settings.json",
    "swing-vectors/result.json",
    "long-paths/result.json",
    "swing-study/result.json",
    "swing-study/audit.json",
    "swing-study/predictions.npz",
    "v84/jepa_swing.py",
    "v84/jepa_frontier.py",
)


def freeze(out, data):
    out.mkdir(parents=True, exist_ok=True)
    p = out / "settings.json"
    if p.exists():
        check(load(p) == data, "different freeze")
    else:
        p.write_text(json.dumps(data, indent=2, allow_nan=False) + "\n")
    return digest(p)


def register(a, out):
    cfg = load(a / "swing-vectors/settings.json")
    vectors = load(a / "swing-vectors/result.json")
    swing = load(a / "swing-study/result.json")
    check(
        [cfg[k] for k in ("first", "split", "limit")] == [8, 24, 38]
        and cfg["groups"] == [64, 128, 112]
        and cfg["long_paths"] == digest(a / "long-paths/result.json")
        and vectors["plan"] == digest(a / "swing-vectors/settings.json")
        and swing["inputs"] == digest(a / "swing-vectors/result.json")
        and swing["predictions"] == digest(a / "swing-study/predictions.npz")
        and load(a / "swing-study/audit.json")["menus"] == 5226,
        "unverified split",
    )
    return freeze(
        out,
        dict(
            inputs={k: digest(a / k) for k in REPORTS},
            source={k: digest(HERE / k) for k in SOURCES},
            models=list(MODELS),
            targets=list(TARGETS),
            penalties=list(PENALTIES),
            folds=FOLDS,
            primary="Medium paired minus Medium terminal mean squared error on final advantage across all 2388 decision pairs. Lower favors distillation.",
            labels="Equal mix of terminal result difference and average over five paired turn boundaries and three perspectives. Terminal padding carries exact scores. Placebo permutes the trajectory component across fit rows before mixing.",
            training="Backbones fitted on shards 0-7. Fit signed ridge regression on unit action differences and unit predicted future differences in 8-23. Choose penalties separately using grouped folds on final outcome difference. Store the coefficients before opening 24-37. The latter panel was previously inspected. All are training matchups.",
            secondary="Direct requires forecast >0.032 and eligibility. Resolve only breaks ties between two searches using a positive forecast. Search ballots are available only for outcome changes. Net rescues and decision metrics are exploratory. Intervals resample unordered matchups together.",
        ),
    )


def dataset(a, train):
    cards = load(a / "swing-vectors/result.json")
    paths = load(a / "long-paths/result.json")
    items = []
    for j in range(8, 24) if train else range(24, 38):
        f = a / f"swing-vectors/{j:03}.npz"
        p = a / "long-paths" / f.name
        check(
            digest(f) == cards["files"][f.name]
            and digest(p) == paths["parts"][j]["sha"],
            "changed shard",
        )
        with np.load(f, allow_pickle=False) as z, np.load(p, allow_pickle=False) as b:
            y = b["y"]
            check(
                str(z["plan"]) == cards["plan"]
                and np.array_equal(z["slots"][:, 0], b["seat"])
                and len(y) == paths["parts"][j]["count"],
                "misaligned positions",
            )
            row = {k: b[k] for k in ("deal", "seat", "turn", "group")}
            row.update(ids=z["ids"], slots=z["slots"], y=y[:, 1] - y[:, 0])
            for m in MODELS:
                row[m] = encode(z[m + "_delta"], z[m + "_q"])
            if train:
                row["target"] = training_targets(y, b["x"], b["end"])
            items.append(row)
    return {k: np.concatenate([i[k] for i in items]) for k in items[0]}


def run(a, out, plan):
    tr = dataset(a, True)
    check(len(tr["y"]) == 2838 and np.count_nonzero(tr["y"]) == 216, "fit population")
    heads = {}
    for m in MODELS:
        weights, spec = fit(tr[m], tr["target"], tr["group"])
        heads[m] = dict(weights=weights.tolist(), **spec)
        print("fit", m, spec["penalties"], flush=True)
    label = 2 * tr["target"][:, 1] - tr["y"]
    frozen = freeze(
        out / "fit",
        dict(
            plan=plan,
            models=heads,
            fit=len(label),
            changed=int(np.count_nonzero(tr["y"])),
            dense_only=int(np.sum((abs(label) > 0.032) & (tr["y"] == 0))),
        ),
    )
    d = dataset(a, False)
    check(all(not set(tr[k]) & set(d[k]) for k in ("deal", "group")), "overlap")
    panel = Panel(d["y"], d["group"], d["deal"])
    check(
        len(panel.y) == 2388 and panel.take.sum() == 201 and panel.groups == 110,
        "test population",
    )
    with np.load(a / "swing-study/predictions.npz", allow_pickle=False) as old:
        check(
            all(
                np.array_equal(d[k], old[k])
                for k in ("deal", "group", "y", "ids", "slots", "turn", "seat")
            ),
            "different votes",
        )
        allowed, f, s = [old[k] for k in ("allowed", "five", "stop")]
    preds = {}
    metrics = {}
    for m in MODELS:
        pred = predict(d[m], np.asarray(heads[m]["weights"]))
        for j, name in enumerate(TARGETS):
            key = m + "_" + name
            z = pred[:, j]
            preds[key] = z
            stats = dict(
                mse=float(np.mean((z - panel.y) ** 2)),
                vs_terminal=comparison(panel, z, pred[:, 0]),
                vs_placebo=comparison(panel, z, pred[:, 2]),
                correct=int(np.sum((z * panel.y) > 0)),
            )
            for rule, mask in ballot(allowed, f, s, z).items():
                other = ballot(allowed, f, s, pred[:, 0])[rule]
                votes = panel.vote(mask, f)
                votes["vs_terminal"] = panel.diff(panel.y * (mask.astype(int) - other))
                if rule == "direct":
                    votes["proposals"] = int(mask.sum())
                stats[rule] = votes
            metrics[key] = stats
            print(
                key,
                round(stats["mse"], 7),
                stats["correct"],
                stats["direct"]["net"],
                stats["resolve"]["net"],
                flush=True,
            )
    primary = metrics["medium_paired"]["vs_terminal"]
    np.savez_compressed(out / "scores.npz", **preds)
    result = dict(
        plan=plan,
        fit=frozen,
        scores=digest(out / "scores.npz"),
        methods=metrics,
        primary=primary,
        pairs=len(panel.y),
        changed=int(panel.take.sum()),
        matchups=panel.groups,
        five=panel.vote(f, f),
        either=panel.vote(f | s, f),
        eligible=int(allowed.sum()),
        paired_vs_control=comparison(
            panel, preds["jepa_paired"], preds["control_paired"]
        ),
    )
    freeze(out / "comparison", result)
    print("primary", primary)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("run", type=Path)
    parser.add_argument("--register-only", action="store_true")
    args = parser.parse_args()
    out = args.run / "distill"
    check(args.register_only or (out / "settings.json").is_file(), "register first")
    plan = register(args.run, out)
    if not args.register_only:
        run(args.run, out, plan)
