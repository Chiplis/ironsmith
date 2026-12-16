"""Exploratory breakdown of fixed-five decisions on the existing training audit."""

import json
from pathlib import Path
import sys

import numpy as np
from jepa_extension_random import bootstrap
from jepa_frontier import load, check, digest


def study(a):
    inputs = {
        k: digest(a / k)
        for k in (
            "pool/audit.json",
            "pool/result.json",
            "pool/votes/settings.json",
            "triage/result.json",
            "triage/predictions.npz",
            "resample-panel/deals/settings.json",
            "resample-panel/result.json",
        )
    }
    result = load(a / "pool/result.json")
    audit = load(a / "pool/audit.json")
    check(
        audit["source"] == inputs["pool/result.json"]
        and result["votes"] == inputs["pool/votes/settings.json"]
        and load(a / "triage/result.json")["predictions"]
        == inputs["triage/predictions.npz"]
        and load(a / "resample-panel/result.json")["schedule"]
        == inputs["resample-panel/deals/settings.json"],
        "changed panel or votes",
    )
    votes = load(a / "pool/votes/settings.json")["rows"]
    cases = load(a / "resample-panel/deals/settings.json")["cases"]
    d = np.load(a / "triage/predictions.npz", allow_pickle=False)
    y, group, deal = d["y"].astype(int), d["group"], d["deal"]
    check(
        np.array_equal(y, d["y"])
        and len(y) == 2388
        and len(np.unique(group)) == 110
        and len(np.unique(deal)) == 406,
        "different training experiment",
    )
    seen = set()
    labels = np.full(len(y), "tie", dtype="<U10")
    gains = {k: np.zeros_like(y) for k in ("uniform", "history", "pooled")}
    for c in cases:
        for q in c["queries"]:
            i = q["id"]
            v = votes[str(i)]
            check(
                i not in seen
                and abs(y[i]) == 1
                and q["broad"] == v["eligible"]
                and (c["seed"], q["seat"], q["turn"])
                == (v["seed"], v["seat"], v["turn"])
                == (deal[i], d["seat"][i], d["turn"][i]),
                "misaligned case",
            )
            seen.add(i)
            if v["eligible"]:
                labels[i] = "primary" if q["primary"] else "omitted"
                for k in gains:
                    gains[k][i] = int(v["accept"][k]) * y[i]
            else:
                labels[i] = "unreached"
    check(
        set(np.flatnonzero(y)) == seen
        and len(votes) == len(seen) == audit["decisions"]
        and (labels == "unreached").sum() == len(seen) - audit["eligible"],
        "missing training case",
    )
    for k, x in gains.items():
        r = result["methods"][k]
        check(
            (sum(x > 0), sum(x < 0), sum(x)) == (r["gains"], r["losses"], r["net"]),
            "different aggregate",
        )

    def summary(x):
        return dict(
            rescues=int(sum(x > 0)),
            losses=int(sum(x < 0)),
            net=int(x.sum()),
            net95=bootstrap(group, x),
            rescued_deals=len(np.unique(deal[x > 0])),
            harmed_deals=len(np.unique(deal[x < 0])),
        )

    sections = {}
    for name in ("primary", "omitted"):
        selected = labels == name
        score = {k: np.where(selected, x, 0) for k, x in gains.items()}
        gap = score["history"] - score["uniform"]
        sections[name] = dict(
            cases=int(selected.sum()),
            opportunities=int(sum(selected & (y > 0))),
            **{k: summary(x) for k, x in score.items()},
            difference=int(sum(gap)),
            interval95=bootstrap(group, gap)
        )
    return dict(
        program=digest(Path(__file__)),
        inputs=inputs,
        groups=110,
        deals=406,
        ties=int(sum(labels == "tie")),
        unreached=int(sum(labels == "unreached")),
        sections=sections,
        interpretation="Exploratory decomposition of nonzero training interventions. All 110 matchup groups are resampled, including groups with zero effect. These are individual decisions, not full games.",
    )


if __name__ == "__main__":
    a = Path(sys.argv[1])
    result = study(a)
    (a / "spare-study.json").write_text(json.dumps(result, indent=2))
    print(result["sections"])
