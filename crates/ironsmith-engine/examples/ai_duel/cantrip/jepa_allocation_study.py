"""Fit and audit action-aware allocation on the original training interventions."""

from pathlib import Path
import json, sys
import numpy as np
from jepa_allocation import fit, allocate, encode, ARMS, SEED, TREES
from jepa_triage_study import gather
from jepa_frontier import check, load, digest
from jepa_extension_audit import estimates
from jepa_extension import MARGIN, evaluate, work
from jepa_extension_random import bootstrap
from jepa_worlds import manifest

HERE = Path(__file__).resolve().parent
FILES = (
    "recurrence/result.json",
    "triage/result.json",
    "triage/predictions.npz",
    "extension/weights/settings.json",
    "path-fit-38/weights/settings.json",
    "long-paths/result.json",
    "breadth/moves.npz",
)


def register(a):
    import sklearn

    t = load(a / FILES[1])
    check(
        t["predictions"] == digest(a / FILES[2])
        and t["decisions"] == 2388
        and t["groups"] == 110,
        "wrong reference",
    )
    manifest(
        a / "allocation",
        dict(
            source={p.name: digest(p) for p in sorted(HERE.glob("*.py"))},
            inputs={f: digest(a / f) for f in FILES},
            names=digest(Path("names.json")),
            texts=digest(Path("texts.json")),
            seed=SEED,
            trees=TREES,
            library=sklearn.__version__,
            arms=list(ARMS),
            primary="Net first-draw rescues for context minus the switch rule, subject to fixed-five turn and prompt limits. Cluster bootstrap of all 110 unordered training matchups. Also report second verification requests.",
            target="Averaged positive margin excess and signed gain for a selected intervention, per predicted extra work. One preview plus visible action categories, phase, turn and teacher card properties. No future retry, card identity, deal, outcome or known cost as features.",
            controls="Bare removes the menu. Imitation keeps the menu and predicts only the later switch and cost. All use the same calibration and frozen depth evaluator.",
            scope="Exploratory split. Shards 0 through 23 fit the evaluator. For ranking, reserve groups divisible by four for cutoff selection at 95 percent of both work limits. Score 24 through 37. One simulated intervention per alternative, no fresh verification cost or shared continuations.",
        ),
    )


def data(a, first, last):
    report = load(a / "long-paths/result.json")
    pos = 0 if first == 0 else 4215
    d, kind, admitted = gather(
        a, report, range(first, last), pos, 4215 if first == 0 else None
    )
    info = load(Path("texts.json"))
    texts = [""] + [info.get(n, "") for n in load(Path("names.json"))]
    hashes = load(a / "recurrence/result.json")["files"]
    rows = []
    for j in range(first, last):
        f = a / f"recurrence/{j:03}.json.gz"
        check(digest(f) == hashes[f.name], "wrong contexts")
        rows.extend(load(f)["rows"])
    for key in ("seat", "turn", "deal"):
        check(
            np.array_equal(d[key], [r["seed" if key == "deal" else key] for r in rows]),
            "misaligned context",
        )
    ctx = np.array(
        [
            encode(
                r["old"],
                r["new"],
                r["phase"],
                r["reply"],
                r["turn"],
                r["duplicate"],
                texts[r["card"]],
            )
            for r in rows
        ],
        float,
    )
    model = load(a / FILES[3])["model"]
    fixed = load(a / FILES[4])["models"]["static-5"]
    gap = estimates(d, model, fixed, 160)[0]
    h, _ = evaluate(d["x"], d["end"], model)
    cost = lambda h: work(d["end"], d["cost"], h)[:, :2]
    return (
        dict(
            x=d["x"][:, :, :1],
            t=d["end"][:, :, :1],
            context=ctx,
            group=d["group"],
            allowed=admitted,
            deep=cost(h),
            preview=cost(1),
            ref=cost(5) * (kind == "resources")[:, None],
            gap=gap,
            y=d["y"][:, 1] - d["y"][:, 0],
        ),
        d["deal"],
    )


def save_models(out, train):
    rules = {}
    for arm in ARMS:
        model, spec = fit(**train, arm=arm)
        dest = out / f"{arm}.npz"
        if dest.exists():
            with np.load(dest, allow_pickle=False) as z:
                check(
                    set(model) == set(z)
                    and all(np.array_equal(z[k], v) for k, v in model.items()),
                    "different exported model",
                )
        else:
            np.savez_compressed(dest, **model)
        rules[arm] = dict(**spec, sha=digest(dest))
        print(arm, spec, flush=True)
    manifest(out / "weights", dict(plan=digest(out / "settings.json"), rules=rules))


def summarize(chosen, costs, ref, y, deal, group, requests, total):
    success = chosen & (y > 0)
    loss = chosen & (y < 0)
    delta = y * (chosen.astype(float) - ref.astype(float))
    return dict(
        kept=int(chosen.sum()),
        rescues=int(success.sum()),
        harms=int(loss.sum()),
        net=int(y[chosen].sum()),
        rescued_deals=int(len(np.unique(deal[success]))),
        work=costs.sum(0).tolist(),
        within=bool(np.all(costs.sum(0) <= total)),
        requests=int(requests.sum()),
        difference=int(delta.sum()),
        interval95=bootstrap(group, delta),
        helped=int((delta > 0).sum()),
        hurt=int((delta < 0).sum()),
    )


def run(a, register_only):
    out = a / "allocation"
    check(register_only or (out / "settings.json").exists(), "register first")
    register(a)
    if register_only:
        print("Registered", digest(out / "settings.json"), flush=True)
        return
    train, ids = data(a, 0, 24)
    save_models(out, train)
    rules = load(out / "weights/settings.json")["rules"]
    test, deal = data(a, 24, 38)
    with np.load(a / FILES[2], allow_pickle=False) as z:
        base = dict(z)
    gap = test["gap"]
    y = test["y"]
    group = test["group"]
    allowed = test["allowed"]
    budget = test["ref"].sum(0)
    check(
        (len(y), len(np.unique(group)), len(train["y"])) == (2388, 110, 4215)
        and not np.intersect1d(ids, deal).size
        and not np.intersect1d(group, train["group"]).size,
        "wrong split",
    )
    check(
        np.array_equal(y, base["y"])
        and np.allclose(gap, base["selective"], atol=1e-10, rtol=0)
        and np.array_equal(deal, base["deal"])
        and np.array_equal(group, base["group"]),
        "different evaluator",
    )
    pred = dict(**test, deal=deal)
    stats = {}
    ref = base["switch_kept"]
    for name in ("switch", *ARMS):
        if name == "switch":
            go = base["switch_extend"]
        else:
            rule = rules[name]
            f = out / f"{name}.npz"
            check(digest(f) == rule["sha"], "different model")
            with np.load(f, allow_pickle=False) as z:
                go, rank = allocate(
                    test["x"], test["t"], test["context"], dict(z), rule
                )
            go &= allowed
            pred[name + "_rank"] = rank
        costs = np.where(go[:, None], test["deep"], test["preview"]) * allowed[:, None]
        selected = go & (gap >= MARGIN)
        check((~allowed | go | ~test["t"].any((1, 2))).all(), "skipped terminal")
        if name == "switch":
            check(
                np.array_equal(costs, base["switch_cost"])
                and np.array_equal(selected, ref),
                "wrong reference",
            )
        pred[name + "_extend"] = go
        pred[name + "_selected"] = selected
        stats[name] = summarize(
            selected, costs, ref, y, deal, group, go & (gap >= MARGIN / 2), budget
        )
    for name in ARMS[1:]:
        contrast = y * (
            pred["context_selected"].astype(float) - pred[name + "_selected"]
        )
        stats[name]["context_minus_control"] = dict(
            delta=int(contrast.sum()), interval95=bootstrap(group, contrast)
        )
    f = out / "predictions.npz"
    if f.exists():
        with np.load(f, allow_pickle=False) as z:
            check(
                set(z) == set(pred)
                and all(np.array_equal(z[k], v) for k, v in pred.items()),
                "inconsistent predictions",
            )
    else:
        np.savez_compressed(f, **pred)
    report = dict(
        plan=digest(out / "settings.json"),
        weights=digest(out / "weights/settings.json"),
        predictions=digest(f),
        pairs=len(y),
        groups=len(np.unique(group)),
        budget=budget.tolist(),
        stats=stats,
    )
    dest = out / "result.json"
    if dest.exists():
        check(load(dest) == report, "different result")
    else:
        dest.write_text(json.dumps(report, indent=2) + "\n")
    print(stats, flush=True)


if __name__ == "__main__":
    run(Path(sys.argv[1]), "--register-only" in sys.argv)
