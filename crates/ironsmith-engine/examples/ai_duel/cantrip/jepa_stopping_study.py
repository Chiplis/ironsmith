"""Compare successive stopping decisions on the recorded training interventions."""

from pathlib import Path
import json, sys
import numpy as np

from jepa_frontier import digest, load, check
from jepa_stopping import (
    pools,
    prepare,
    learn,
    run_policy,
    STAGES,
    RULES,
    MARGIN,
    SHARE,
    PRICES,
)

HERE = Path(__file__).resolve().parent


def commit(path, record):
    if path.exists():
        check(load(path) == record, "changed " + path.name)
    else:
        path.parent.mkdir(exist_ok=True, parents=True)
        tmp = path.with_suffix(".tmp")
        tmp.write_text(json.dumps(record, indent=2, allow_nan=False) + "\n")
        tmp.replace(path)


def register(a):
    out = a / "stopping"
    files = [
        "long-paths/result.json",
        "extension/weights/settings.json",
        "path-fit-38/weights/settings.json",
        "triage/result.json",
        "triage/audit.json",
        "breadth/result.json",
    ]
    check(
        load(a / "triage/result.json")["data"] == digest(a / "breadth/result.json")
        and load(a / "triage/audit.json")["source"] == digest(a / "triage/result.json"),
        "wrong baseline",
    )
    check(
        load(a / "extension/weights/settings.json")["training"]
        == [x["sha"] for x in load(a / "long-paths/result.json")["parts"][:24]],
        "different evaluator fit",
    )
    plan = dict(
        stages=list(STAGES),
        prices=PRICES.tolist(),
        margin=MARGIN,
        share=SHARE,
        cap=160,
        rules=list(RULES),
        inputs={k: digest(a / k) for k in files},
        sources={
            k: digest(HERE / k)
            for k in (
                "jepa_stopping.py",
                "jepa_stopping_study.py",
                "jepa_frontier.py",
                "jepa_path_value.py",
                "test_jepa_stopping.py",
            )
        },
        primary="Net rescues of the outcome policy minus the switch screen on 2388 recorded training interventions. Require both prompt and turn limits of fixed five on the original shortlist. Bootstrap all unordered matchup groups.",
        fit="At each depth regress the change in signed vote utility and extra work from continuing, working backward from nine. Four disjoint matchup folds supply held-out suffix choices for each regression. For positive votes utility is the paired win difference minus 0.032. The frozen evaluators were fit on shards 0 through 23 including the calibration groups. Calibration group IDs divisible by four select the lowest affordable price using work alone.",
        secondary="Replace win differences with the nine-turn evaluator gap. Also measure both without a prompt cap. Retain earlier controls for context. No validation, confirmation or reserved transformer pairs.",
        scope="Previously explored training split. One recorded world per alternative, no second draw or live menu sharing. Charge full requested stage even at a partial stop. The last complete common boundary scores a partial path.",
    )
    commit(out / "settings.json", plan)
    return out


def records(a, start, end):
    parts = load(a / "long-paths/result.json")["parts"]
    check(len(parts) == 38 and (start, end) in [(0, 24), (24, 38)], "unexpected shards")
    arrays = []
    for j in range(start, end):
        p = a / "long-paths" / f"{j:03}.npz"
        check(digest(p) == parts[j]["sha"], "changed archive")
        with np.load(p, allow_pickle=False) as z:
            check(len(z["y"]) == parts[j]["count"], "bad count")
            arrays.append(dict(z))
    d = {k: np.concatenate([z[k] for z in arrays]) for k in arrays[0]}
    q = a / "breadth/moves.npz"
    report = load(a / "breadth/result.json")
    check(digest(q) == report["data"], "wrong menus")
    lo = sum(r["count"] for r in parts[:start])
    s = slice(lo, lo + len(d["x"]))
    with np.load(q, allow_pickle=False) as z:
        for k in ("deal", "seat", "turn", "y"):
            check(np.array_equal(d[k], z[k][s]), "misaligned " + k)
        return d, z["admitted"][s], z["kind"][s] == "resources"


def fit(a, out):
    d, allowed, main = records(a, 0, 24)
    controller = load(a / "extension/weights/settings.json")["model"]
    five = load(a / "path-fit-38/weights/settings.json")["models"]["static-5"]
    evaluator = pools(controller["short"], five, controller["long"])
    p = prepare(d, allowed, main, evaluator)
    reward = d["y"][:, 1] - d["y"][:, 0]
    check(
        len(reward) == 4215 and np.isin(reward, [-1, 0, 1]).all(),
        "bad training targets",
    )
    rules = {}
    for k in RULES:
        model = learn(p, reward if k == "outcomes" else p["gaps"][:, -1])
        rules[k] = model
        cal = model["calibration"]
        print(
            "fit",
            k,
            model["price"],
            cal["fit"],
            cal["held"],
            cal["used"],
            cal["reference"],
            flush=True,
        )
    cfg = dict(plan=digest(out / "settings.json"), rules=rules, evaluator=evaluator)
    commit(out / "weights/settings.json", cfg)
    return d


def measure(a, out, train):
    saved = load(out / "weights/settings.json")
    check(saved["plan"] == digest(out / "settings.json"), "wrong weights")
    d, allowed, main = records(a, 24, 38)
    file = a / "triage/predictions.npz"
    check(
        digest(file) == load(a / "triage/result.json")["predictions"],
        "different reference",
    )
    with np.load(file, allow_pickle=False) as z:
        ref = dict(z)
    for k in ("group", "deal", "turn", "seat"):
        check(np.array_equal(d[k], ref[k]), "different panel")
        if k in ("group", "deal"):
            check(not np.intersect1d(train[k], d[k]).size, "overlapping groups")
    y = d["y"][:, 1] - d["y"][:, 0]
    check(np.array_equal(y, ref["y"]) and len(y) == 2388, "wrong outcome")
    costs = ref["fixed-main_cost"].sum(0)
    scores = {k: d[k] for k in ("deal", "turn", "seat", "group")}
    scores.update(gain=y, allowed=allowed)
    groups, g = np.unique(d["group"], return_inverse=True)
    sample = np.random.default_rng(9221).integers(len(groups), size=(5000, len(groups)))

    def contrast(kept, base):
        diff = y * (kept.astype(float) - ref[base + "_kept"])
        by = np.bincount(g.reshape(-1), weights=diff)
        sums = by[sample].sum(1)
        return dict(
            delta=float(diff.sum()),
            interval95=np.quantile(sums, [0.025, 0.975]).tolist(),
            helped=int((diff > 0).sum()),
            hurt=int((diff < 0).sum()),
        )

    checks = {}
    for k, rule in saved["rules"].items():
        for cap in (160, 10**6):
            name = k if cap == 160 else k + "-uncapped"
            answer = run_policy(d, allowed, saved["evaluator"], rule, cap)
            for field, arr in answer.items():
                scores[name + "_" + field] = arr
            votes = answer["keep"]
            rescued = votes & (y > 0)
            lost = votes & (y < 0)
            spend = answer["cost"].sum(0)
            check(
                np.all(votes <= allowed)
                and np.array_equal(answer["request"] > 0, allowed),
                "ineligible",
            )
            checks[name] = dict(
                extended={str(h): int((answer["request"] == h).sum()) for h in STAGES},
                truncated=int((answer["used"] < answer["request"]).sum()),
                votes=int(votes.sum()),
                rescues=int(rescued.sum()),
                harms=int(lost.sum()),
                net=float(y[votes].sum()),
                rescued_deals=len(np.unique(d["deal"][rescued])),
                harmed_deals=len(np.unique(d["deal"][lost])),
                turns=int(spend[0]),
                prompts=int(spend[1]),
                within_budget=bool((spend <= costs).all()),
                comparisons={
                    b: contrast(votes, b)
                    for b in ("switch", "fixed-main", "selective-main", "selective-all")
                },
            )
            print(
                name,
                checks[name]["net"],
                spend.tolist(),
                checks[name]["comparisons"]["switch"],
                flush=True,
            )
    f = out / "predictions.npz"
    if f.exists():
        with np.load(f, allow_pickle=False) as z:
            check(
                set(z) == set(scores)
                and all(np.array_equal(z[k], v) for k, v in scores.items()),
                "changed scores",
            )
    else:
        tmp = f.with_suffix(".tmp.npz")
        np.savez_compressed(tmp, **scores)
        tmp.replace(f)
    commit(
        out / "result.json",
        dict(
            plan=saved["plan"],
            weights=digest(out / "weights/settings.json"),
            data=digest(f),
            control=digest(file),
            groups=len(groups),
            checks=len(y),
            budget=costs.tolist(),
            methods=checks,
        ),
    )


if __name__ == "__main__":
    a = Path(sys.argv[1])
    check(
        "--register-only" in sys.argv or (a / "stopping/settings.json").exists(),
        "register first",
    )
    out = register(a)
    if "--register-only" not in sys.argv:
        train = fit(a, out)
        measure(a, out, train)
