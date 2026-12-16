"""Which rescues disappear between a recorded continuation and a resampled vote?"""

from pathlib import Path
import json, sys
import numpy as np
from jepa_frontier import load, check, digest
from jepa_swing import Panel


def analyze(a):
    inputs = {}

    def read(k):
        inputs[k] = digest(a / k)
        return load(a / k)

    def table(k):
        cfg = read(k + "/result.json")
        p = k + "/predictions.npz"
        inputs[p] = digest(a / p)
        check(inputs[p] == cfg["predictions"], "stale predictions")
        with np.load(a / p, allow_pickle=False) as z:
            return {key: z[key] for key in z}

    scored = table("memory-study")
    old = table("path-fit-38")
    triage = table("triage")
    check(
        read("path-fit-38/audit.json")["report"] == inputs["path-fit-38/result.json"],
        "unverified original",
    )
    check(
        read("memory-audit/result.json")["study"] == inputs["memory-study/result.json"],
        "unverified memory",
    )
    y = scored["y"]
    deal = scored["deal"]
    group = scored["group"]
    mask = scored["allowed"]
    f, s = scored["five"], scored["stop"]
    check(
        len(y) == 2388
        and np.sum(y > 0) == 80
        and np.sum(y < 0) == 121
        and np.array_equal(y, np.diff(old["y"], axis=1).flatten())
        and np.array_equal(y, triage["y"]),
        "mismatched outcome",
    )
    for field in ("deal", "group"):
        check(
            np.array_equal(scored[field], old[field])
            and np.array_equal(scored[field], triage[field]),
            "wrong order",
        )
    recorded = mask & (triage["five"] >= 0.032)
    check(
        np.isfinite(old["static-5"]).all()
        and np.isfinite(triage["five"]).all()
        and np.array_equal(recorded, mask & (old["static-5"] >= 0.032))
        and np.array_equal(recorded, triage["fixed-all_kept"]),
        "different fixed estimate",
    )
    votes = read("pool/votes/settings.json")["rows"]
    pool = read("pool/result.json")
    check(
        read("pool/audit.json")["source"] == inputs["pool/result.json"]
        and inputs["pool/votes/settings.json"] == pool["votes"],
        "different votes",
    )
    cases = read("resample-panel/deals/settings.json")["cases"]
    check(
        read("resample-panel/result.json")["schedule"]
        == inputs["resample-panel/deals/settings.json"],
        "changed queries",
    )
    seen = set()
    first = {}
    history = np.zeros(len(y), bool)
    for key, sampler in [("resample", "uniform"), ("hand-panel", "history")]:
        files = read(key + "/result.json")["files"]
        gaps = np.full(len(y), np.nan)
        for j, case in enumerate(cases):
            name = f"{j:03}.json.gz"
            p = a / key / name
            check(digest(p) == files[name], "changed rollout")
            for q, r in zip(case["queries"], load(p)["results"], strict=True):
                i = q["id"]
                vote = votes[str(i)]
                rec = r["record"]
                check(
                    (i, key) not in seen
                    and r["id"] == i
                    and vote["eligible"] == q["broad"] == mask[i]
                    and case["seed"] == deal[i] == vote["seed"]
                    and (q["turn"], q["seat"]) == (old["turn"][i], old["seat"][i])
                    and rec["observation"] == q["obs"] == scored["ids"][i]
                    and rec["choices"] == q["choices"],
                    "wrong root",
                )
                seen.add((i, key))
                arm = rec["arms"]["static-5"]
                accept = bool(mask[i] and arm["status"] == "change")
                check(accept == vote["accept"][sampler], "different decision")
                if sampler == "uniform":
                    check(f[i] == accept, "different fixed result")
                else:
                    history[i] = accept
                if arm["gaps"]:
                    gaps[i] = arm["gaps"][0]
        first[sampler] = gaps
    check(
        seen
        == {(int(i), k) for i in np.flatnonzero(y) for k in ("resample", "hand-panel")}
        and len(votes) == 201,
        "missing evidence",
    )
    panel = Panel(y, group, deal)
    positive = y > 0

    def count(chosen):
        p = positive & chosen
        n = (y < 0) & chosen
        return dict(
            rescues=int(p.sum()),
            lost=int(n.sum()),
            rescued_deals=len(np.unique(deal[p])),
            harmed_deals=len(np.unique(deal[n])),
            net=int(y[chosen].sum()),
        )

    def contrast(one, two):
        return panel.diff((one.astype(int) - two) * y)

    neither = mask & ~f & ~s
    both = mask & f & s
    split = mask & (f != s)
    partitions = dict(both=both, split=split, neither=neither, excluded=~mask)
    check(np.all(sum(v.astype(int) for v in partitions.values()) == 1), "overlap")
    buckets = {}
    for key, take in partitions.items():
        summary = dict(
            total=count(take),
            recorded=count(take & recorded),
            memory_positive=count(take & (scored["jepa_memory"] > 0)),
            history=count(take & history),
        )
        for k, gap in first.items():
            summary[k + "_initial"] = {
                n: count(take & idx)
                for n, idx in dict(
                    no_sample=~np.isfinite(gap),
                    veto=gap < -0.01,
                    weak=(gap >= -0.01) & (gap < 0.016),
                    close=(gap >= 0.016) & (gap < 0.032),
                    clear=gap >= 0.032,
                ).items()
            }
        buckets[key] = summary
    transfer = {}
    for k, gap in first.items():
        valid = mask & np.isfinite(gap)
        single = valid & (gap >= 0.032)
        final = f if k == "uniform" else history
        check(not np.any(final & ~valid), "unsupported decision")
        transfer[k] = dict(
            missing=count(mask & ~valid),
            original_valid=count(valid & recorded),
            first=count(single),
            both=count(single & recorded),
            only_recorded=count(valid & recorded & ~single),
            only_first=count(single & ~recorded),
            final=count(final),
            delta_sampling=contrast(single, valid & recorded),
            delta_approval=contrast(final, single),
        )
    return dict(
        inputs=inputs,
        program=digest(Path(__file__)),
        cap_differences=int((abs(old["static-5"] - triage["five"]) > 1e-6).sum()),
        cap_disagreements=int((recorded != (mask & (old["static-5"] >= 0.032))).sum()),
        partitions=buckets,
        transfer=transfer,
        recorded=count(recorded),
        fixed=count(f),
        adaptive=count(s),
        either=count(f | s),
        all_three=count(f | s | history),
        missed_all=count(mask & ~f & ~s & ~history),
        recorded_missed_all=count(mask & ~f & ~s & ~history & recorded),
        groups=panel.groups,
        deals=len(np.unique(deal)),
        all=len(y),
        unchanged=int((y == 0).sum()),
        scope="Exploratory counterfactual diagnostics only. Original futures used to label each intervention are unavailable to a player. The first valid draw uses the same 0.032 threshold. Both searches use a uniform sampler with common draws. The third vote uses the history sampler. Missing draws remain separate. Differences resample whole training matchups, with zero credit on all unchanged outcomes.",
    )


if __name__ == "__main__":
    a = Path(sys.argv[1])
    out = analyze(a)
    dest = a / "vote-overlap-104.json"
    if dest.is_file():
        check(load(dest) == out, "different report")
    else:
        dest.write_text(json.dumps(out, indent=2, allow_nan=False))
    for k in (
        "recorded",
        "fixed",
        "adaptive",
        "either",
        "all_three",
        "missed_all",
        "recorded_missed_all",
    ):
        print(k, out[k])
