"""After collection, join predictions to outcomes and resample all original matchups."""

from collections import Counter
from pathlib import Path
import sys, time, json
import numpy as np
from jepa_frontier import check, load
from jepa_features import digest
from jepa_extension_random import bootstrap
from jepa_resample import FIVE, SELECTIVE
from jepa_resample_run import register, audit
from jepa_worlds import read, manifest

METHODS = {
    "fixed-main": FIVE,
    "selective-main": SELECTIVE,
    "fixed-all": FIVE,
    "selective-all": SELECTIVE,
    "switch": SELECTIVE,
}
BASE = "selective-main"


def status(key, arms, main, broad):
    if not (main if key.endswith("-main") else broad):
        return "excluded"
    data = arms[METHODS[key]]
    if key == "switch" and data["status"] != "unavailable" and not data["advance"]:
        return "screened"
    return data["status"]


def interval(d, g):
    return dict(
        net=int(d.sum()),
        net95=bootstrap(g, d),
        gains=int((d > 0).sum()),
        losses=int((d < 0).sum()),
    )


def measure(data, prediction):
    y, g, deal = prediction["y"], prediction["group"], prediction["deal"]
    check(
        np.isin(y, [-1, 0, 1]).all() and sorted(data) == np.flatnonzero(y).tolist(),
        "incomplete changed decisions",
    )
    used = {}
    table = {}
    for key in METHODS:
        selected = np.zeros(len(y), bool)
        states = np.full(len(y), "unchanged", dtype="<U16")
        for i, row in data.items():
            check(
                deal[i] == row["deal"]
                and prediction["seat"][i] == row["seat"]
                and prediction["turn"][i] == row["turn"],
                "wrong training prompt",
            )
            states[i] = status(key, row["arms"], row["primary"], row["broad"])
            selected[i] = states[i] == "change"
        used[key] = selected
        original = prediction[key + "_kept"]
        rescued = selected & (y > 0)
        harms = selected & (y < 0)

        def counts(mask):
            return dict(Counter(states[mask].tolist()))

        table[key] = dict(
            net=int(y[selected].sum()),
            rescues=int(rescued.sum()),
            harms=int(harms.sum()),
            rescued_deals=len(np.unique(deal[rescued])),
            harmed_deals=len(np.unique(deal[harms])),
            previous_net=int(y[original].sum()),
            previous_rescues_retained=int((original & rescued).sum()),
            previous_rescues_missed=int((original & ~selected & (y > 0)).sum()),
            different_rescues=int((rescued & ~original).sum()),
            possible_rescue=counts(y > 0),
            possible_harm=counts(y < 0),
            vs_recorded=interval(y * (selected.astype(float) - original), g),
        )
    for k in METHODS:
        table[k]["vs_shortlist"] = interval(y * (used[k].astype(float) - used[BASE]), g)
    contrasts = {}
    for k, j in (
        ("switch", "selective-main"),
        ("selective-main", "fixed-main"),
        ("selective-all", "fixed-all"),
        ("switch", "selective-all"),
        ("selective-all", "selective-main"),
    ):
        contrasts[k + "_minus_" + j] = interval(
            y * (used[k].astype(float) - used[j]), g
        )
    return dict(
        unchanged=int((y == 0).sum()),
        groups=len(np.unique(g)),
        deals=len(np.unique(deal)),
        methods=table,
        contrasts=contrasts,
    )


def run(a, follow):
    cases, weights = register(a)
    src = a / "resample"
    out = a / "resample-report"
    triage = load(a / "triage/result.json")
    check(
        load(a / "resample-panel/settings.json")["source"]
        == digest(a / "triage/result.json")
        and digest(a / "triage/predictions.npz") == triage["predictions"],
        "different checks",
    )
    plan = digest(src / "settings.json")
    manifest(
        out,
        dict(
            program=digest(__file__),
            run=plan,
            study=triage["predictions"],
            bootstrap=digest(Path(__file__).with_name("jepa_extension_random.py")),
            contrast="switch minus selective-main. Study includes all nonzero differences, with zeros for the remaining unchanged interventions. Paired intervals resample every original training matchup including zero-effect ones.",
        ),
    )
    if follow:
        while not (src / "result.json").exists():
            time.sleep(45)
    r = load(src / "result.json")
    check(r["plan"] == plan and len(r["files"]) == len(cases), "wrong panel")
    data = {}
    costs = 0.0
    errors = Counter()
    stops = Counter()
    matched = 0
    direct = []
    for i, case in enumerate(cases):
        path = src / f"{i:03}.json.gz"
        check(digest(path) == r["files"][path.name], "changed sample")
        item = read(path)
        audit(case, item, plan, weights)
        if item["repeat"]:
            direct.append(item["repeat"])
        costs += item["seconds_cpu"]
        for q, v in zip(case["queries"], item["results"], strict=True):
            k = q["id"]
            check(k not in data, "duplicate intervention")
            record = v["record"]
            errors.update(record["errors"])
            for event in record["samples"]:
                traces = event.get("traces", {})
                matched += len(traces) == 2
                for t in traces.values():
                    if t["stopped"]:
                        stops[t["stopped"]] += 1
            data[k] = dict(
                deal=case["seed"],
                seat=q["seat"],
                turn=q["turn"],
                primary=q["primary"],
                broad=q["broad"],
                arms=record["arms"],
            )
    check(
        len(data) == r["requests"]
        and abs(r["cpu_seconds"] - costs) < 1e-6
        and direct == [r["repeat"]],
        "inconsistent audit",
    )
    with np.load(a / "triage/predictions.npz", allow_pickle=False) as d:
        stats = measure(data, dict(d))
    for name, row in stats["methods"].items():
        check(
            row["previous_net"] == triage["methods"][name]["net"],
            "changed original outcome",
        )
        print(
            name,
            row["rescues"],
            row["harms"],
            row["net"],
            row["vs_shortlist"],
            flush=True,
        )
    report = dict(
        plan=digest(out / "settings.json"),
        source=digest(src / "result.json"),
        cpu_seconds=costs,
        draw_errors=errors,
        paired_draws=matched,
        arm_truncations=stops,
        **stats,
    )
    (out / "result.tmp").write_text(json.dumps(report, indent=2) + "\n")
    (out / "result.tmp").replace(out / "result.json")


if __name__ == "__main__":
    run(Path(sys.argv[1]), "--follow" in sys.argv)
