"""Estimate when to trust two sampled lines, using fresh draws on both sides of the split."""

from pathlib import Path
import json, sys, time
import numpy as np
from jepa_features import digest
from jepa_frontier import check, load
from jepa_worlds import manifest
from jepa_crossed import setup
from jepa_resample_run import audit
from jepa_repeat_panel import check_case
from jepa_swing import Panel, train, predict, FOLDS, PENALTIES
from jepa_trust import ARMS, RULES, extract, decide, choose

HERE = Path(__file__).resolve().parent
SOURCES = (
    "jepa_trust.py",
    "jepa_trust_study.py",
    "test_jepa_trust.py",
    "jepa_swing.py",
    "jepa_allocation.py",
    "jepa_breadth.py",
    "jepa_distance.py",
    "jepa_crossed.py",
    "jepa_resample_run.py",
    "jepa_repeat_panel.py",
    "jepa_repeat.py",
    "jepa_resample.py",
)
INPUTS = (
    "crossed/registration.json",
    "crossed/settings.json",
    "crossed/deals/settings.json",
    "resample-panel/deals/settings.json",
    "resample/result.json",
    "repeat-panel/result.json",
    "swing-study/result.json",
    "swing-study/audit.json",
    "breadth/result.json",
    "long-paths/result.json",
)


def register(a):
    cfg = load(a / "crossed/registration.json")
    check(
        cfg["deals"] == 206
        and cfg["groups"] == 122
        and cfg["probes"] == 317
        and cfg["plan"] == digest(a / "crossed/settings.json")
        and cfg["cases"] == digest(a / "crossed/deals/settings.json"),
        "unknown training draw schedule",
    )
    out = a / "trust"
    manifest(
        out,
        dict(
            sources={k: digest(HERE / k) for k in SOURCES},
            inputs={k: digest(a / k) for k in INPUTS},
            vocab={k: digest(Path(k)) for k in ("names.json", "texts.json")},
            arms=list(ARMS),
            rules=list(RULES),
            penalties=list(PENALTIES),
            folds=FOLDS,
            bootstrap=84124,
            primary="Net rescues using full to resolve disagreements minus the union of the five-turn and learned stopping policies. Retain votes supported by both. On disagreement, change only if the log odds of helping are positive. Bootstrap paired effects over all 110 held matchup groups.",
            secondary="Compare a strict veto, context only, votes only and trajectory only. Conditional log loss over all 201 reversals with a constant fit prior when forecasts are missing. Compare to the menu-only model.",
            scope="Use the fresh sampled probes of all 317 reversals in 4215 fitting interventions. Fit only those with usable paths. Apply once to the separate 201 reversals in 2388 previously examined training checks. No label join before the fitting archive is complete. Existing evaluators include fitting games. Zero effects give no credit. These metrics cannot identify full-game win rate, availability or cost across all decisions.",
        ),
    )
    return out


def labels(a, start, end):
    ref = load(a / "long-paths/result.json")
    batches = []
    for j in range(start, end):
        p = a / f"long-paths/{j:03}.npz"
        check(digest(p) == ref["parts"][j]["sha"], "altered targets")
        with np.load(p, allow_pickle=False) as archive:
            batches.append(
                {k: archive[k] for k in ("y", "deal", "group", "seat", "turn")}
            )
    data = {k: np.concatenate([v[k] for v in batches]) for k in batches[0]}
    data["y"] = data["y"][:, 1] - data["y"][:, 0]
    return data


def inputs(a, training, controls, models, texts):
    root = a / "crossed"
    if training:
        base = root / "base"
        extra = root / "extra"
        ref = load(root / "result.json")
        check(
            ref["registration"] == digest(root / "registration.json")
            and ref["plan"] == digest(root / "settings.json")
            and len(ref["files"]) == 206
            and ref["requests"] == 317
            and ref["proof"],
            "incomplete archive",
        )
        cases = load(root / "deals/settings.json")["cases"]
        d = labels(a, 0, 24)
        fplan = eplan = ref["plan"]
    else:
        base = a / "resample"
        extra = a / "repeat-panel"
        ref = load(base / "result.json")
        more = load(extra / "result.json")
        cases = load(a / "resample-panel/deals/settings.json")["cases"]
        d = labels(a, 24, 38)
        fplan = digest(base / "settings.json")
        eplan = digest(extra / "settings.json")
    seen = set()
    rows = {}
    pair = {}
    for j, case in enumerate(cases):
        name = f"{j:03}.json.gz"
        bh, eh = digest(base / name), digest(extra / name)
        if training:
            check(
                ref["files"][name] == dict(base=bh, extra=eh), "modified fitting files"
            )
        else:
            check(
                ref["files"][name] == bh == more["files"][name]["parent"]
                and more["files"][name]["result"] == eh,
                "modified check files",
            )
        path = a / "card-games-0" / f"{case['file']:04}.json.gz"
        check(digest(path) == case["sha"], "wrong original deal")
        game = load(path)[case["position"]]
        check(
            case["seed"] == game["seed"] and case["pair"] == game["pair"],
            "mismatched game",
        )
        search, stop = load(base / name), load(extra / name)
        audit(case, search, fplan, controls)
        check_case(case, j, search, stop, models, eplan, bh)
        for q, r, e in zip(
            case["queries"], search["results"], stop["results"], strict=True
        ):
            i = q["id"]
            row = game["rows"][q["index"]]
            check(
                i not in seen
                and case["seed"] == d["deal"][i]
                and d["seat"][i] == q["seat"] == row["actor"]
                and d["turn"][i] == q["turn"] == row["turn"]
                and pair.setdefault(tuple(sorted(case["pair"])), d["group"][i])
                == d["group"][i],
                "misaligned comparison",
            )
            seen.add(i)
            record, answer = r["record"], e["answer"]
            t = extract(row, texts, record, answer)
            if t is not None:
                check(t["allowed"] == q["broad"], "eligibility")
                rows[i] = (t, row, record, answer)
    check(
        sorted(seen) == np.flatnonzero(d["y"]).tolist()
        and len(seen) == (317 if training else 201)
        and len(set(pair.values())) == len(pair),
        "lost or duplicated reversal",
    )
    index = np.array(sorted(rows))
    z = {k: np.stack([rows[i][0]["x"][k] for i in index]) for k in ARMS}
    return d, index, z, rows


def run(a, out):
    plan = digest(out / "settings.json")
    source = digest(a / "crossed/result.json")
    _, _, _, controls, models = setup(a, False)
    book = load(Path("texts.json"))
    texts = [""] + [book.get(k, "") for k in load(Path("names.json"))]
    fit, idx, z, _ = inputs(a, True, controls, models, texts)
    heads = {k: train(z[k], fit["y"][idx], fit["group"][idx]) for k in ARMS}
    prior = float(np.log(np.sum(fit["y"] > 0) / np.sum(fit["y"] < 0)))
    manifest(out / "heads", dict(plan=plan, source=source, heads=heads, prior=prior))
    d, j, v, rows = inputs(a, False, controls, models, texts)
    check(
        not set(fit["group"]) & set(d["group"])
        and not set(fit["deal"]) & set(d["deal"]),
        "overlapping checks",
    )
    study = load(a / "swing-study/result.json")
    check(
        study["predictions"] == digest(a / "swing-study/predictions.npz"),
        "reference altered",
    )
    f = np.zeros(len(d["y"]), bool)
    s = f.copy()
    for i in j:
        f[i], s[i] = rows[i][0]["five"], rows[i][0]["stop"]
    with np.load(a / "swing-study/predictions.npz", allow_pickle=False) as archive:
        for k, r in dict(**d, five=f, stop=s).items():
            check(np.array_equal(r, archive[k]), "mismatched control " + k)
    panel = Panel(d["y"], d["group"], d["deal"])
    check(panel.groups == 110, "unexpected number of groups")

    def review(mask):
        entry = panel.vote(mask, f)
        entry["vs_either"] = panel.diff((mask.astype(int) - (f | s)) * d["y"])
        return entry

    baselines = {
        k: review(vote)
        for k, vote in dict(five=f, stopping=s, either=f | s, both=f & s).items()
    }
    scores = {}
    report = {}
    votes = {}
    for k in ARMS:
        p = np.full(len(f), prior)
        p[j] = predict(v[k], heads[k]["weights"])
        scores[k] = p
        report[k] = panel.metrics(p)
        for rule in RULES:
            chosen = np.array(
                [decide(a0, b0, c0, rule) for a0, b0, c0 in zip(f, s, p, strict=True)]
            )
            if k == "full":
                for i in j:
                    _, row, r, e = rows[i]
                    check(
                        choose(row, texts, r, e, heads[k]["weights"], rule)
                        == r["choices"][int(chosen[i])],
                        "not reproducible from public menu",
                    )
            votes[k + "_" + rule] = chosen
            report[k][rule] = review(chosen)
    np.savez_compressed(
        out / "predictions.npz", **d, **scores, **votes, five=f, stop=s, usable=j
    )
    summary = dict(
        plan=plan,
        source=source,
        heads=digest(out / "heads/settings.json"),
        predictions=digest(out / "predictions.npz"),
        primary=report["full"]["resolve"]["vs_either"],
        vs_menu=panel.compare(scores["full"], scores["menu"]),
        fit=len(fit["y"]),
        check=len(d["y"]),
        fit_with_path=len(idx),
        check_with_path=len(j),
        groups=panel.groups,
        methods=report,
        controls=baselines,
    )
    p = out / "result.tmp"
    p.write_text(json.dumps(summary, indent=2) + "\n")
    p.replace(out / "result.json")
    print(summary["primary"], summary["vs_menu"])


if __name__ == "__main__":
    root = Path(sys.argv[1])
    only = "--register-only" in sys.argv
    check(only or (root / "trust/settings.json").is_file(), "register first")
    out = register(root)
    print("Registered", digest(out / "settings.json"), flush=True)
    if not only:
        if "--follow" in sys.argv:
            while not (root / "crossed/result.json").is_file():
                time.sleep(45)
        run(root, out)
