"""Account for prospective verification while allocating computation on a first draw."""

from pathlib import Path
import sys
import numpy as np

from jepa_stopping_study import commit, records
from jepa_stopping import MARGIN, STAGES, prepare, run_policy
from jepa_verification_policy import PRICES, FEES, LIMIT, learn, apply_policy
from jepa_frontier import digest, load, check

HERE = Path(__file__).resolve().parent


def register(a):
    out = a / "verification-policy"
    check(
        load(a / "stopping/audit.json")["study"] == digest(a / "stopping/result.json")
        and load(a / "stopping/result.json")["weights"]
        == digest(a / "stopping/weights/settings.json")
        and load(a / "triage/result.json")["weights"]
        == digest(a / "triage/weights/settings.json"),
        "unaudited sources",
    )
    for parent in ("stopping", "triage"):
        spec = load(a / parent / "settings.json")
        for k, h in spec["sources" if parent == "stopping" else "code"].items():
            check(digest(HERE / k) == h, "changed shared file " + k)
    for k, h in load(a / "stopping/settings.json")["inputs"].items():
        check(digest(a / k) == h, "changed training input")
    commit(
        out / "settings.json",
        dict(
            source={
                p.name: digest(p) for p in HERE.iterdir() if p.suffix in (".rs", ".py")
            },
            parent=digest(a / "stopping/audit.json"),
            switch=digest(a / "triage/weights/settings.json"),
            stages=list(STAGES),
            prices=PRICES.tolist(),
            fees=FEES.tolist(),
            share=LIMIT,
            cap=160,
            primary="Net rescues of the three-way decision versus switch. Require first draw costs within the two five-turn limits, combined proxy costs and verification count at most switch. Bootstrap all unordered training matchup groups.",
            secondary="Apply a single verification threshold to the previous forecast policy. Fit the lowest affordable cutoff on calibration only. Compare both to the unfiltered forecast policy.",
            fit="Fit using nine-turn forecast differences on shards 0 to 23. Omit group IDs divisible by four from the decision fit. On those groups select the affordable policy with highest total deep forecast gain after a 0.032 margin. First-draw budget uses the original shortlist. Reserve five percent on all five constraints.",
            protocol="When a deeper estimate is requested, allow all moves to continue. At a stop, a rival must be nominated for verification and meet the reduced 0.016 margin. At nine turns or an interrupted continuation require 0.032. At most one selective second path per menu. This experiment counts the original same-trajectory vote if the first draw reaches 0.032. It estimates work by charging another selective pass on that trajectory. It cannot count wins on fresh draws.",
        ),
    )
    return out


def measured(p, req, ask):
    first = np.zeros((len(req), 2), int)
    for i, h in enumerate(STAGES):
        m = req == h
        first[m] = p["work"][m, i]
    check(np.isin(req, [0, *STAGES]).all() and not (ask & (req == 0)).any(), "bad stop")
    return np.column_stack((first, first + p["check"] * ask[:, None], ask)).astype(int)


def setup(a, fit, teacher):
    from jepa_extension import horizon, work
    from jepa_extension_audit import estimates
    from jepa_triage import extend

    controller = load(a / "extension/weights/settings.json")["model"]
    screen = load(a / "triage/weights/settings.json")["rules"]["switch"]
    d, eligible, main = records(a, 0, 24) if fit else records(a, 24, 38)
    p = prepare(d, eligible, main, teacher["evaluator"])
    select = horizon(d["x"], d["end"], controller)
    gap = estimates(d, controller, teacher["evaluator"]["5"], 160)[0]
    advance = extend(d["x"], d["end"], screen) & eligible
    p["check"] = work(d["end"], d["cost"], select)[:, :2]
    switch = dict(
        request=np.where(eligible, np.where(advance, select, 1), 0),
        gap=gap,
        ask=advance & (gap >= MARGIN / 2),
        keep=advance & (gap >= MARGIN),
    )
    cost = measured(p, switch["request"], switch["ask"])
    m = d["group"] % 4 == 0 if fit else np.ones(len(eligible), bool)
    p["budget"] = np.r_[p["reference"][m].sum(0), cost[m].sum(0)[2:]]
    p["mask"] = m
    frozen = run_policy(
        d, eligible, teacher["evaluator"], teacher["rules"]["forecasts"]
    )
    frozen["ask"] = frozen["gap"] >= MARGIN / 2
    return d, p, switch, frozen


def threshold(p, frozen):
    ask = frozen["ask"]
    v = frozen["gap"]
    ids = p["mask"]
    for q in np.unique(np.r_[MARGIN / 2, v[ids & ask], 1.01]):
        bill = measured(p, frozen["request"], v >= q)[ids].sum(0)
        if (bill <= LIMIT * p["budget"]).all():
            return dict(cutoff=float(q), bill=bill.tolist())
    raise ValueError("cannot meet the budget even without verification")


def run(a, out):
    source = load(a / "stopping/weights/settings.json")
    train, p, s, f = setup(a, True, source)
    rule = learn(p)
    simple = threshold(p, f)
    uncapped = apply_policy(train, p["allowed"], source["evaluator"], rule, cap=10**6)
    bill = measured(p, uncapped["request"], uncapped["ask"])[p["mask"]].sum(0)
    cal = rule["calibration"]
    check(
        np.array_equal(bill, cal["work"][cal["selected"]]),
        "inconsistent online decisions",
    )
    print(
        "cal",
        cal["budget"],
        bill.tolist(),
        simple["bill"],
        rule["price"],
        rule["fee"],
        flush=True,
    )
    commit(
        out / "weights/settings.json",
        dict(plan=digest(out / "settings.json"), rule=rule, simple=simple),
    )
    frozen = load(out / "weights/settings.json")
    d, p, base, old = setup(a, False, source)
    for k in ("group", "deal"):
        check(not np.intersect1d(train[k], d[k]).size, "training overlap")
    with np.load(a / "triage/predictions.npz", allow_pickle=False) as ref:
        check(
            np.array_equal(ref["switch_kept"], base["keep"])
            and np.array_equal(
                ref["switch_cost"], measured(p, base["request"], base["ask"])[:, :2]
            )
            and np.array_equal(ref["selective"], base["gap"]),
            "changed baseline",
        )
    with np.load(a / "stopping/predictions.npz", allow_pickle=False) as ref:
        for k in ("gap", "keep", "request"):
            check(np.array_equal(ref["forecasts_" + k], old[k]), "changed parent")
    asked = old["gap"] >= frozen["simple"]["cutoff"]
    control = dict(old, ask=asked, keep=asked & old["keep"])
    result = apply_policy(d, p["allowed"], source["evaluator"], frozen["rule"])
    panels = dict(switch=base, forecast=old, threshold=control, joint=result)
    y = d["y"][:, 1] - d["y"][:, 0]
    ids = np.unique(d["group"], return_inverse=True)[1].reshape(-1)
    n = int(ids.max()) + 1
    rng = np.random.default_rng(9221)
    draws = rng.integers(n, size=(5000, n))

    def compare(take, ref):
        delta = y * (take.astype(float) - panels[ref]["keep"])
        sums = np.bincount(ids, weights=delta)[draws].sum(1)
        return dict(
            net=float(delta.sum()),
            interval95=np.quantile(sums, [0.025, 0.975]).tolist(),
            helped=int((delta > 0).sum()),
            hurt=int((delta < 0).sum()),
        )

    report = {}
    scores = dict(y=y, group=d["group"], deal=d["deal"], seat=d["seat"], turn=d["turn"])
    for k, t in panels.items():
        keep = t["keep"]
        ask = t["ask"]
        charge = measured(p, t["request"], ask)
        cost = charge.sum(0)
        check(
            np.array_equal(keep, ask & (t["gap"] >= MARGIN))
            and np.all(ask <= p["allowed"]),
            "ineligible vote",
        )
        for key, v in dict(t, cost=charge).items():
            scores[k + "_" + key] = v
        report[k] = dict(
            votes=int(keep.sum()),
            net=int(y[keep].sum()),
            rescues=int((y[keep] > 0).sum()),
            harms=int((y[keep] < 0).sum()),
            rescued_deals=len(np.unique(d["deal"][keep & (y > 0)])),
            costs=cost.tolist(),
            within_budget=bool((cost <= p["budget"]).all()),
            comparisons={r: compare(keep, r) for r in panels if r != k},
        )
        print(
            k,
            report[k]["net"],
            cost.tolist(),
            report[k]["within_budget"],
            compare(keep, "switch"),
            flush=True,
        )
    file = out / "scores.npz"
    if not file.exists():
        tmp = file.with_suffix(".tmp.npz")
        np.savez_compressed(tmp, **scores)
        tmp.replace(file)
    with np.load(file, allow_pickle=False) as z:
        check(
            set(z) == set(scores)
            and all(np.array_equal(z[k], v) for k, v in scores.items()),
            "changed scores",
        )
    commit(
        out / "result.json",
        dict(
            plan=frozen["plan"],
            weights=digest(out / "weights/settings.json"),
            scores=digest(file),
            budget=p["budget"].tolist(),
            methods=report,
            pairs=len(y),
            groups=n,
        ),
    )


if __name__ == "__main__":
    root = Path(sys.argv[1])
    check(
        "--register-only" in sys.argv
        or (root / "verification-policy/settings.json").exists(),
        "register first",
    )
    out = register(root)
    if "--register-only" not in sys.argv:
        run(root, out)
