"""Measure what changes when the same recommendation needs a second fresh world."""

from pathlib import Path
import sys, json, time
from collections import Counter
import numpy as np
from jepa_frontier import check, load, digest
from jepa_worlds import manifest


def classify(gap):
    check(len(gap) <= 2 and np.isfinite(gap).all(), "bad votes")
    first = bool(gap and gap[0] >= 0.032)
    second = len(gap) == 2 and min(gap) >= -0.01 and sum(gap) >= 0.064
    if len(gap) == 2:
        reason = "change" if second else "decline"
    elif not gap:
        reason = "unavailable"
    else:
        reason = "weak" if gap[0] < 0.016 else "insufficient"
    return first, second, reason


def contrast(one, two, y, group, deal):
    def stats(v):
        good = v & (y > 0)
        bad = v & (y < 0)
        return dict(
            gains=int(good.sum()),
            harms=int(bad.sum()),
            net=int(y[v].sum()),
            gained_deals=len(np.unique(deal[good])),
            harmed_deals=len(np.unique(deal[bad])),
        )

    diff = (two.astype(int) - one.astype(int)) * y
    g = np.unique(group, return_inverse=True)[1].flatten()
    paired = np.bincount(g, weights=diff)
    check(len(paired) == 110, "check groups")
    boot = np.random.default_rng(79213).choice(paired, size=(12000, len(paired))).sum(1)
    return dict(
        one=stats(one),
        two=stats(two),
        lost_votes=stats(one & ~two),
        new_votes=stats(two & ~one),
        net_change=int(diff.sum()),
        interval95=np.percentile(boot, [2.5, 97.5]).tolist(),
    )


def main(a, register, follow):
    out = a / "draw-transfer"
    source = a / "resample"
    control = a / "resample-report"
    manifest(
        out,
        dict(
            program=digest(Path(__file__)),
            plan=digest(source / "settings.json"),
            cases=digest(a / "resample-panel/deals/settings.json"),
            control=digest(control / "settings.json"),
            original=digest(a / "triage/predictions.npz"),
            primary="Paired net number of changed winners with two draws minus one fresh draw, under the switch rule. Use first available gap >= .032 in one draw. Keep the original margin, floor, early stops and proposal screen for two. Secondary contrasts on selective and fixed controls.",
            scope="Exploratory estimate on training checks. Zero effects retained. All labels joined only after the 123 matched cases and their original report are complete.",
        ),
    )
    if register:
        return
    if follow:
        while not (control / "result.json").is_file():
            time.sleep(15)
    report = load(control / "result.json")
    archive = load(source / "result.json")
    check(
        len(archive["files"]) == 123
        and archive["requests"] == 201
        and report["source"] == digest(source / "result.json"),
        "incomplete uniform comparison",
    )
    choices = {}
    for i, case in enumerate(load(a / "resample-panel/deals/settings.json")["cases"]):
        path = source / f"{i:03}.json.gz"
        check(digest(path) == archive["files"][path.name], "corrupt intervention")
        item = load(path)
        for q, p in zip(case["queries"], item["results"], strict=True):
            k = p["id"]
            v = p["record"]
            check(
                k not in choices
                and k == q["id"]
                and v["choices"] == q["choices"]
                and v["observation"] == q["obs"],
                "prompt mismatch",
            )
            choices[k] = (q, v["arms"], case["seed"])
    with np.load(a / "triage/predictions.npz", allow_pickle=False) as d:
        y, group, deal = d["y"], d["group"], d["deal"]
        check(
            len(y) == 2388
            and sorted(choices) == np.flatnonzero(y).tolist()
            and len(choices) == 201,
            "missing intervention",
        )
        results = {}
        for method in (
            "switch",
            "fixed-main",
            "fixed-all",
            "selective-main",
            "selective-all",
        ):
            first = np.zeros(len(y), bool)
            second = first.copy()
            excluded = Counter()
            for k, (q, arms, seed) in choices.items():
                check(seed == deal[k], "changed deal")
                arm = arms["static-5" if method.startswith("fixed") else "selective-9"]
                f, s, reason = classify(arm["gaps"])
                check(arm["status"] == reason, "wrong vote")
                if not q["primary" if method.endswith("main") else "broad"]:
                    continue
                if (
                    method == "switch"
                    and not arm["advance"]
                    and reason != "unavailable"
                ):
                    continue
                first[k], second[k] = f, s
                if reason in ("insufficient", "unavailable"):
                    excluded[reason] += 1
            metrics = contrast(first, second, y, group, deal)
            ref = report["methods"][method]
            check(
                [metrics["two"][x] for x in ("gains", "harms", "net")]
                == [ref[x] for x in ("rescues", "harms", "net")],
                "different reported choices",
            )
            metrics.update(missing=excluded)
            results[method] = metrics
    rec = dict(
        plan=digest(out / "settings.json"),
        source=digest(control / "result.json"),
        methods=results,
    )
    (out / "result.json").write_text(json.dumps(rec, indent=2) + "\n")
    print(results["switch"], flush=True)


if __name__ == "__main__":
    main(Path(sys.argv[1]), "--register-only" in sys.argv, "--follow" in sys.argv)
