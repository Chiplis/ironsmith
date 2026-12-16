"""Registered evaluation of adaptive computation on training trajectories."""

from pathlib import Path
import json, sys, time
import numpy as np
from jepa_long_paths import DEPTH, SPLIT, LIMIT, validate
from jepa_contrast import groups
from jepa_worlds import manifest
from jepa_frontier import load, check
from jepa_features import digest
from jepa_extension import fit_controller, evaluate, work, BUDGET, MARGIN
from jepa_path_value import fit, score
from jepa_reversal import evaluate as compare


def register(a):
    folder = a / "long-paths"
    p = load(folder / "settings.json")
    check(
        p["limit"] == LIMIT == 38
        and p["split"] == SPLIT == 24
        and p["depth"] == DEPTH == 9
        and p["paths"] == digest(a / "paths-38/result.json"),
        "different paths",
    )
    plan = dict(
        source=digest(folder / "settings.json"),
        control=digest(a / "path-fit-38/weights/settings.json"),
        code={
            f: digest(Path(__file__).with_name(f))
            for f in [
                "jepa_extension_fit.py",
                "jepa_extension.py",
                "jepa_long_paths.py",
                "jepa_reversal.py",
                "jepa_contrast.py",
                "jepa_path_screen.py",
                "jepa_path_value.py",
            ]
        },
        primary="Net rescues at margin 0.032 versus frozen static five on shards 24 to 37. Require no more active branch turns and encoded menu counts than static five. No full-game inference.",
        training="Shards 0 to 23 only. Unordered matchup IDs divisible by four for budget calibration. Fit turn weights and a reversal classifier on remaining groups.",
        budget=BUDGET,
        margin=MARGIN,
        secondary="Fixed three and nine. Errors in outcome difference. Fraction above the native 160-prompt budget as an optimistic proxy. Matched 95% bootstrap intervals over unordered matchups.",
    )
    check(plan["code"]["jepa_long_paths.py"] == p["program"], "different collector")
    manifest(a / "extension", plan)
    return plan


def collect(a, report, indices):
    check(
        report["settings"] == digest(a / "long-paths/settings.json")
        and len(report["parts"]) == LIMIT,
        "incomplete paths",
    )
    base = load(a / "paths-38/result.json")
    mapping = groups(load(a / "paths-38/settings.json")["shards"], SPLIT)
    parts = []
    for j in indices:
        name = f"{j:03}.npz"
        p = a / "long-paths" / name
        q = a / "paths-38" / name
        check(
            digest(p) == report["parts"][j]["sha"]
            and digest(q) == base["parts"][j]["sha"],
            "changed shard",
        )
        with np.load(p, allow_pickle=False) as f, np.load(q, allow_pickle=False) as old:
            part = {k: f[k] for k in f.files}
            validate(part, old)
            check(
                all(
                    mapping[d] == (j, g)
                    for d, g in zip(part["deal"], part["group"], strict=True)
                ),
                "wrong group",
            )
        parts.append(part)
    return {k: np.concatenate([p[k] for p in parts]) for k in parts[0]}


def fit_policy(d):
    calibration = d["group"] % 4 == 0
    x, t, cost = d["x"], d["end"], d["cost"]
    y = d["y"][:, 1] - d["y"][:, 0]
    keep = ~calibration

    def learn(h):
        return fit(x[keep], t[keep], y[keep], d["group"][keep], h, False)

    return fit_controller(x, t, cost, calibration, learn(3), learn(9))


def measure(d, plan, ref):
    x, t, cost = d["x"], d["end"], d["cost"]
    y = d["y"][:, 1] - d["y"][:, 0]
    h, v = evaluate(x, t, plan)
    fixed = {
        k: score(x, t, m) for k, m in [(3, plan["short"]), (5, ref), (9, plan["long"])]
    }
    rows = {f"fixed-{k}": (k, s) for k, s in fixed.items()}
    rows["selective"] = h, v
    control = fixed[5][:, 1] - fixed[5][:, 0]
    budget = work(t, cost, 5).sum(0)
    results = {}
    scores = dict(
        group=d["group"], deal=d["deal"], turn=d["turn"], seat=d["seat"], y=y, horizon=h
    )
    for k, (depth, values) in rows.items():
        pred = values[:, 1] - values[:, 0]
        w = work(t, cost, depth)
        used = w.sum(0)
        admitted = pred >= MARGIN
        stats = compare(y, pred, control, d["group"])
        for key in ("net_vs_guide", "net_vs_guide95"):
            stats[key.replace("guide", "five")] = stats.pop(key)
        results[k] = dict(
            **stats,
            turns=int(used[0]),
            menus=int(used[1]),
            over160=int(used[2]),
            relative=(used[:2] / budget[:2]).tolist(),
            within_budget=bool((used[:2] <= budget[:2]).all()),
            rescued_deals=len(np.unique(d["deal"][admitted & (y == 1)])),
            harmed_deals=len(np.unique(d["deal"][admitted & (y == -1)])),
        )
        scores[k] = pred
        scores[k + "_work"] = w
    return (
        dict(
            decisions=len(y),
            matchups=len(np.unique(d["group"])),
            deals=len(np.unique(d["deal"])),
            depths={int(k): int((h == k).sum()) for k in np.unique(h)},
            methods=results,
        ),
        scores,
    )


def run(a, follow):
    plan = register(a)
    out = a / "extension"
    source = a / "long-paths/result.json"
    if follow:
        while not source.exists():
            time.sleep(10)
    report = load(source)
    tr = collect(a, report, range(SPLIT))
    check(
        load(a / "path-fit-38/weights/settings.json")["data"]
        == digest(a / "paths-38/result.json"),
        "changed five-turn model",
    )
    ref = load(a / "path-fit-38/weights/settings.json")["models"]["static-5"]
    policy = fit_policy(tr)
    manifest(
        out / "weights",
        dict(
            program=digest(out / "settings.json"),
            training=[r["sha"] for r in report["parts"][:SPLIT]],
            model=policy,
        ),
    )
    print("calibration", policy["calibration"], flush=True)
    frozen = load(out / "weights/settings.json")["model"]
    d = collect(a, report, range(SPLIT, LIMIT))
    check(
        not np.intersect1d(tr["group"], d["group"]).size
        and not np.intersect1d(tr["deal"], d["deal"]).size
        and len(tr["deal"]) + len(d["deal"]) == report["decisions"],
        "leakage",
    )
    r, scores = measure(d, frozen, ref)
    np.savez(out / "scores.tmp.npz", **scores)
    (out / "scores.tmp.npz").replace(out / "scores.npz")
    record = dict(
        plan=digest(out / "settings.json"),
        source=digest(source),
        weights=digest(out / "weights/settings.json"),
        predictions=digest(out / "scores.npz"),
        **r,
    )
    (out / "result.tmp").write_text(json.dumps(record, indent=2) + "\n")
    (out / "result.tmp").replace(out / "result.json")
    for k, v in r["methods"].items():
        print(
            k,
            v["net"],
            v["net_vs_five95"],
            v["relative"],
            v["over160"],
            round(v["mse"], 6),
        )


if __name__ == "__main__":
    a = Path(sys.argv[1])
    if "--register-only" in sys.argv:
        register(a)
    else:
        run(a, "--follow" in sys.argv)
