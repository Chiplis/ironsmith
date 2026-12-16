"""Measure pooled-prior search on the full frozen training panel, including ties."""

from pathlib import Path
import sys, time, json
from collections import Counter
import numpy as np
import torch
from jepa_frontier import check, load
from jepa_features import digest
from jepa_hand_panel import setup, check_prior
from jepa_pool_plan import register
from jepa_pool_replay import run as replays
from jepa_pool import resolve
from jepa_resample_run import audit
from jepa_resample_report import interval
from jepa_resample import FIVE
from jepa_worlds import manifest, read


def evidence(a, cases, weights, prior):
    reports = [load(a / k / "result.json") for k in ("resample", "hand-panel")]
    expected = [f"{i:03}.json.gz" for i in range(len(cases))]
    for folder, rep in zip(("resample", "hand-panel"), reports):
        check(
            rep["requests"] == 201
            and rep["plan"] == digest(a / folder / "settings.json")
            and sorted(rep["files"]) == expected,
            "incomplete arm",
        )
    rows = {}
    work = Counter()
    for case, name in zip(cases, expected, strict=True):
        pair = []
        for k, r in zip(("resample", "hand-panel"), reports):
            p = a / k / name
            check(r["files"][name] == digest(p), p)
            record = read(p)
            audit(case, record, r["plan"], weights)
            if k == "hand-panel":
                check_prior(a, case, record, prior)
            pair.append(record["results"])
        for q, u, h in zip(case["queries"], *pair, strict=True):
            ident = q["id"]
            check(ident not in rows, "repeated ID")
            fallback = not bool(h["prior"]["weights"])
            result = resolve(u["record"], h["record"])
            if fallback:
                check(u["record"] == h["record"], "fallback mismatch")
            eligible = q["broad"]
            states = [v["record"]["arms"][FIVE]["status"] for v in (u, h)]
            if eligible:
                work["eligible"] += 1
                work["fallback"] += int(fallback)
                work["uniform"] += result["uniform_work"]
                work["history"] += result["history_work"]
                work["pooled"] += result["uniform_work"] + (
                    0 if fallback else result["history_work"]
                )
                work["pooled_distinct_salts"] += len(result["paired"])
                work["common_salts"] += len(
                    set(result["uniform"]) & set(result["history"])
                )
                for k, state in zip(("uniform", "history"), states):
                    work[k + "_" + state] += 1
            rows[ident] = dict(
                seed=case["seed"],
                seat=q["seat"],
                turn=q["turn"],
                eligible=eligible,
                fallback=fallback,
                states=states,
                **result,
            )
    return rows, dict(work)


def measure(rows, p):
    y = p["y"].astype(int)
    group = p["group"]
    deal = p["deal"]
    check(
        len(y) == 2388
        and len(np.unique(group)) == 110
        and np.isin(y, [-1, 0, 1]).all()
        and sorted(rows) == np.flatnonzero(y).tolist()
        and len(rows) == 201,
        "different panel",
    )
    votes = {
        k: np.zeros(len(y), int)
        for k in ["uniform", "history", "pooled", "either", "both"]
    }
    for i, row in rows.items():
        check(
            row["seed"] == deal[i]
            and row["turn"] == p["turn"][i]
            and row["seat"] == p["seat"][i],
            "wrong labels",
        )
        if row["eligible"]:
            for k, v in votes.items():
                v[i] = int(row["accept"][k])
    stats = {}
    for k, v in votes.items():
        gain = y * v
        stats[k] = dict(
            **interval(gain, group),
            rescued_deals=len(np.unique(deal[gain > 0])),
            harmed_deals=len(np.unique(deal[gain < 0])),
        )
    comparisons = {}
    for name in ("uniform", "history", "either", "both"):
        delta = votes["pooled"] - votes[name]
        comparisons[name] = dict(
            **interval(y * delta, group),
            changed_interventions=int(np.count_nonzero(delta)),
            changed_deals=len(np.unique(deal[delta != 0])),
            new_rescue=int(((delta > 0) & (y > 0)).sum()),
            new_harm=int(((delta > 0) & (y < 0)).sum()),
            avoided_harm=int(((delta < 0) & (y < 0)).sum()),
            missed_rescue=int(((delta < 0) & (y > 0)).sum()),
        )
    return dict(
        primary=comparisons["uniform"],
        contrasts=comparisons,
        methods=stats,
        nonzero=len(rows),
        ties=int((y == 0).sum()),
        groups=len(np.unique(group)),
        deals=len(np.unique(deal)),
    )


def run(a, follow):
    torch.set_num_threads(1)
    out = a / "pool"
    check((out / "settings.json").exists(), "register first")
    cases = register(a)
    manifest(
        out / "analysis",
        dict(
            plan=digest(out / "settings.json"),
            program=digest(__file__),
            test=digest(Path(__file__).with_name("test_jepa_pool.py")),
            replay=digest(Path(__file__).with_name("jepa_pool_replay.py")),
        ),
    )
    for f in ["hand-panel/comparison.json", "pool/replay/checked/settings.json"]:
        while follow and not (a / f).exists():
            time.sleep(15)
        check((a / f).exists(), "still pending " + f)
    replays(a)
    cfg = load(out / "settings.json")
    _, original, weights, prior = setup(a)
    check(cases == original, "changed cases")
    comparison = load(a / "hand-panel/comparison.json")
    check(
        comparison["inputs"]
        == [digest(a / k / "result.json") for k in ("resample", "hand-panel")],
        "changed controls",
    )
    rows, work = evidence(a, cases, weights, prior)
    # Lock both sets of predictions and paired decisions before opening the labels.
    manifest(
        out / "votes",
        dict(
            source=digest(out / "analysis/settings.json"),
            inputs=comparison["inputs"],
            work=work,
            rows=json.loads(json.dumps(rows)),
        ),
    )
    check(
        digest(a / "triage/predictions.npz") == cfg["inputs"]["triage/predictions.npz"],
        "changed labels",
    )
    with np.load(a / "triage/predictions.npz", allow_pickle=False) as p:
        result = measure(rows, dict(p))
    for k in ["uniform", "history"]:
        ctrl = comparison[k]["methods"]["fixed-all"]
        r = result["methods"][k]
        check(
            all(
                r[x] == ctrl[y]
                for x, y in [
                    ("net", "net"),
                    ("gains", "rescues"),
                    ("losses", "harms"),
                    ("rescued_deals", "rescued_deals"),
                    ("harmed_deals", "harmed_deals"),
                ]
            ),
            "different controls",
        )
    summary = dict(
        **result,
        work=work,
        plan=digest(out / "settings.json"),
        analysis=digest(out / "analysis/settings.json"),
        votes=digest(out / "votes/settings.json"),
        native=digest(out / "replay/checked/settings.json"),
        comparison=digest(a / "hand-panel/comparison.json"),
    )
    path = out / "result.tmp"
    path.write_text(json.dumps(summary, indent=2) + "\n")
    path.replace(out / "result.json")
    print(result["primary"], result["methods"], flush=True)


if __name__ == "__main__":
    run(Path(sys.argv[1]), "--follow" in sys.argv)
