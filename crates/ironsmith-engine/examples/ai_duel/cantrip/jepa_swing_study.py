"""Paired study of action-conditioned latent directions on fresh training matchups."""

from pathlib import Path
import json, sys, time
import numpy as np
from jepa_frontier import check, load
from jepa_features import digest
from jepa_swing_vectors import FIRST, SPLIT, LIMIT, MODELS, setup
from jepa_swing import Panel, train, predict, features, select, PENALTIES, FOLDS
from jepa_worlds import manifest

HERE = Path(__file__).resolve().parent
KINDS = ("future", "action", "score")
RULES = ("resolve", "veto", "direct")
SOURCES = (
    "swing-vectors/settings.json",
    "long-paths/result.json",
    "breadth/result.json",
    "resample-panel/deals/settings.json",
    "resample/result.json",
    "resample-report/result.json",
    "repeat-panel/result.json",
)


def register(a):
    setup(a)
    out = a / "swing-study"
    manifest(
        out,
        dict(
            sources={
                name: digest(HERE / name)
                for name in (
                    "jepa_swing.py",
                    "jepa_swing_study.py",
                    "jepa_swing_vectors.py",
                    "test_jepa_swing.py",
                )
            },
            inputs={f: digest(a / f) for f in SOURCES},
            penalties=list(PENALTIES),
            folds=FOLDS,
            models=MODELS,
            kinds=list(KINDS),
            rules=list(RULES),
            bootstrap=84124,
            primary="Mean natural log loss difference conditional on a change in winner. JEPA Small versus the otherwise matched Small control. Each fits a regularized direction head on normalized differences in the one-turn and three-turn predicted embeddings. Negative favors JEPA.",
            secondary="Compare option token and win-probability differences. Also test Medium. Compare the net rescues when the direction head breaks disagreements between the five-turn and forecast-stopping searches. Compare both automatic rules and the simple intersection and union. Veto applies the head even if the searches agree. Direct occurs without search and is reported over eligible menu pairs.",
            split="Backbone on the first eight shards. Fit the logistic head only on changed outcomes in shards 8 through 23. Select penalty by five grouped folds on those shards alone. Check on 24 through 37, the same previously inspected 2388 training interventions. No validation or confirmation labels.",
            uncertainty="Paired bootstrap resampling all 110 check matchups. No multiple-comparison adjustment. Search counters on zero-effect decisions are unknown and excluded from vote rates. Decision rescues cannot establish full-game win rate.",
        ),
    )
    return out


def data(a, result, begin, end):
    items = []
    ref = load(a / "long-paths/result.json")
    sig = digest(a / "swing-vectors/settings.json")
    for i in range(begin, end):
        src = a / "swing-vectors" / f"{i:03}.npz"
        p = a / "long-paths" / src.name
        check(
            digest(p) == ref["parts"][i]["sha"]
            and digest(src) == result["files"][src.name],
            "changed rows",
        )
        with np.load(src, allow_pickle=False) as z, np.load(
            p, allow_pickle=False
        ) as saved:
            check(
                str(z["plan"]) == sig
                and np.array_equal(z["slots"][:, 0], saved["seat"]),
                "changed feature order",
            )
            item = {k: z[k] for k in z if k != "plan"}
            item.update({k: saved[k] for k in ("turn", "seat", "deal", "group")})
            item["y"] = np.diff(saved["y"], axis=1).flatten()
            items.append(item)
    return {k: np.concatenate([row[k] for row in items]) for k in items[0]}


def matrix(d, model, kind):
    return features(d[model + "_delta"], d[model + "_q"], kind)


def joined(a, d):
    controls = [load(a / k / "result.json") for k in ("resample", "repeat-panel")]
    panels = load(a / "resample-panel/deals/settings.json")["cases"]
    fixed = np.zeros(len(d["y"]), bool)
    adaptive = fixed.copy()
    seen = set()
    for j, case in enumerate(panels):
        name = f"{j:03}.json.gz"
        x, y = [a / k / name for k in ("resample", "repeat-panel")]
        check(
            digest(x)
            == controls[0]["files"][name]
            == controls[1]["files"][name]["parent"]
            and digest(y) == controls[1]["files"][name]["result"],
            "changed search logs",
        )
        for q, b, r in zip(
            case["queries"], load(x)["results"], load(y)["results"], strict=True
        ):
            i = q["id"]
            seat, teacher, alternative = d["slots"][i]
            check(
                i == b["id"] == r["id"]
                and i not in seen
                and d["ids"][i] == q["obs"] == b["record"]["observation"]
                and d["deal"][i] == case["seed"]
                and q["seat"] == seat
                and d["turn"][i] == q["turn"]
                and q["choices"] == b["record"]["choices"]
                and alternative - teacher == q["choices"][1] - q["choices"][0],
                "different action",
            )
            seen.add(i)
            fixed[i] = (
                q["broad"] and b["record"]["arms"]["static-5"]["status"] == "change"
            )
            adaptive[i] = q["broad"] and r["answer"]["methods"]["both"] == "change"
    check(
        len(panels) == 123
        and len(seen) == 201
        and sorted(seen) == np.flatnonzero(d["y"]).tolist(),
        "missing outcomes",
    )
    return fixed, adaptive


def run(a, out):
    plan = digest(out / "settings.json")
    result = load(a / "swing-vectors/result.json")
    check(
        result["plan"] == digest(a / "swing-vectors/settings.json")
        and len(result["files"]) == LIMIT - FIRST,
        "frozen inputs",
    )
    fit = data(a, result, FIRST, SPLIT)
    heads = {}
    for model in MODELS:
        for kind in KINDS:
            heads[model + "_" + kind] = train(
                matrix(fit, model, kind), fit["y"], fit["group"]
            )
    manifest(out / "heads", dict(plan=plan, models=heads))
    check_set = data(a, result, SPLIT, LIMIT)
    d = check_set
    check(
        len(d["y"]) == 2388
        and not set(d["deal"]) & set(fit["deal"])
        and not set(d["group"]) & set(fit["group"]),
        "shared training groups",
    )
    f, s = joined(a, d)
    check(
        digest(a / "breadth/moves.npz") == load(a / "breadth/result.json")["data"],
        "different action list",
    )
    with np.load(a / "breadth/moves.npz", allow_pickle=False) as breadth:
        allowed = breadth["admitted"][4215:]
        check(
            np.array_equal(breadth["deal"][4215:], d["deal"])
            and np.array_equal(np.diff(breadth["y"][4215:], axis=1).ravel(), d["y"]),
            "different targets",
        )
    panel = Panel(d["y"], d["group"], d["deal"])
    check(
        panel.groups == 110 and not np.any((s | f) & ~allowed),
        "ineligible intervention",
    )
    simple = {
        name: panel.vote(mask, f)
        for name, mask in dict(
            five=f,
            stopping=s,
            agreement=f & s,
            either=f | s,
            five_only=f & ~s,
            stop_only=s & ~f,
        ).items()
    }
    for name, r in (
        ("five", load(a / "resample-report/result.json")["methods"]["fixed-all"]),
        ("stopping", load(a / "repeat-panel/result.json")["methods"]["both"]),
    ):
        check(
            all(
                simple[name][k] == r[k]
                for k in ("net", "rescues", "harms", "rescued_deals", "harmed_deals")
            ),
            "wrong control votes",
        )
    stats = {}
    scores = {}
    for model in MODELS:
        for kind in KINDS:
            key = model + "_" + kind
            logits = predict(matrix(d, model, kind), heads[key]["weights"])
            scores[key] = logits
            obj = panel.metrics(logits)
            for rule in RULES:
                mask = allowed & select(f, s, logits, rule)
                obj[rule] = panel.vote(mask, f)
                if rule == "direct":
                    obj[rule]["proposals"] = int(mask.sum())
            stats[key] = obj
    primary = panel.compare(scores["jepa_future"], scores["control_future"])
    for k, v in stats.items():
        v["vs_control"] = panel.compare(scores[k], scores["control_future"])
    base = np.full(len(d["y"]), np.log(np.sum(fit["y"] > 0) / np.sum(fit["y"] < 0)))
    np.savez_compressed(
        out / "predictions.npz",
        **scores,
        five=f,
        stop=s,
        allowed=allowed,
        **{k: d[k] for k in ("ids", "slots", "group", "seat", "turn", "deal", "y")},
    )
    summary = dict(
        plan=plan,
        inputs=digest(a / "swing-vectors/result.json"),
        heads=digest(out / "heads/settings.json"),
        predictions=digest(out / "predictions.npz"),
        primary=primary,
        prior=panel.metrics(base),
        fit=len(fit["y"]),
        fit_flips=int(np.count_nonzero(fit["y"])),
        test=len(d["y"]),
        test_flips=int(np.count_nonzero(d["y"])),
        groups=panel.groups,
        controls=simple,
        methods=stats,
    )
    (out / "result.tmp").write_text(json.dumps(summary, indent=2) + "\n")
    (out / "result.tmp").replace(out / "result.json")
    print("primary", primary, flush=True)
    for k, v in stats.items():
        print(k, round(v["log_loss"], 4), *[v[j]["net"] for j in RULES], flush=True)


if __name__ == "__main__":
    a = Path(sys.argv[1])
    only = "--register-only" in sys.argv
    check(only or (a / "swing-study/settings.json").is_file(), "register first")
    out = register(a)
    if not only:
        if "--follow" in sys.argv:
            while not (a / "swing-vectors/result.json").is_file():
                time.sleep(15)
        run(a, out)
