"""Check the three-way stop decisions and work ledger without rerunning the fit."""

import numpy as np
from pathlib import Path
import json, sys
from jepa_frontier import load, digest, check
from jepa_stopping import observe
from jepa_stopping_study import records
from jepa_stopping_audit import prefix, charge


def run(a):
    root = a / "verification-policy"
    cfg = load(root / "settings.json")
    result = load(root / "result.json")
    frozen = load(root / "weights/settings.json")
    for k, p in (
        ("weights", "weights/settings.json"),
        ("plan", "settings.json"),
        ("scores", "scores.npz"),
    ):
        check(digest(root / p) == result[k], "changed study")
    check(
        frozen["plan"] == result["plan"]
        and cfg["parent"] == digest(a / "stopping/audit.json"),
        "wrong fit",
    )
    for k, h in cfg["source"].items():
        check(digest(a / "v71" / k) == h, "changed source")
    model = frozen["rule"]
    cal = model["calibration"]
    feasible = np.flatnonzero(
        (np.array(cal["work"]) <= 0.95 * np.array(cal["budget"])).all(1)
    )
    pick = feasible[np.argmax(np.array(cal["utility"])[feasible])]
    check(
        pick == cal["selected"]
        and model["price"] == cfg["prices"][pick]
        and model["fee"] == cfg["fees"][pick],
        "incorrect price selection",
    )
    d, broad, main = records(a, 24, 38)
    v = load(a / "stopping/weights/settings.json")["evaluator"]
    x, t = d["x"], d["end"]
    n = len(t)
    check(n == 2388, "wrong panel")
    limit = np.minimum.accumulate((d["cost"].cumsum(2) <= 160).all(1), axis=1).sum(1)
    req = broad.astype(int)
    nominated = np.zeros(n, bool)
    partial = np.zeros(n, bool)
    for h, next_h in ((1, 2), (2, 3), (3, 5), (5, 7), (7, 9)):
        ready = (req == h) & (limit >= h)
        first, second = prefix(x, t, h, v)
        z = observe(x, t, h, v)[1][:, 0]
        fit = model["stages"][str(h)]
        estimate, price = (z @ fit["ask"]).T
        value, work, verification = (z @ fit["more"]).T
        q = estimate - np.maximum(price, 0.01) * model["price"] - model["fee"]
        extra = (
            value
            - np.maximum(work, 0.01) * model["price"]
            - np.clip(verification, 0, 1) * model["fee"]
        )
        done = t[:, :, h - 1]
        cannot = (
            done.all(1) | (done[:, 0] & (first == 1)) | (done[:, 1] & (second == 0))
        )
        verify = np.where(second - first >= 0.016, q, -np.inf)
        go = ready & ~cannot & (extra > np.maximum(0, verify))
        nominated |= ready & ~go & (verify > 0)
        req[go] = next_h
    depth = np.minimum(limit, req)
    gaps = np.zeros(n)
    for h in range(1, 10):
        u, w = prefix(x, t, h, v)
        ix = depth == h
        gaps[ix] = (w - u)[ix]
    partial = depth < req
    nominated |= (gaps >= 0.032) & (partial | (depth == 9))
    with np.load(root / "scores.npz", allow_pickle=False) as f:
        ans = dict(f)
    with np.load(a / "stopping/predictions.npz", allow_pickle=False) as f:
        old = dict(f)
    with np.load(a / "triage/predictions.npz", allow_pickle=False) as f:
        ctrl = dict(f)
    check(np.array_equal(depth, ans["joint_used"]), "incorrect fallback")
    y = d["y"][:, 1] - d["y"][:, 0]
    group = np.unique(d["group"], return_inverse=True)[1].reshape(-1)
    check(
        np.array_equal(y, ans["y"])
        and all(
            np.array_equal(d[k], ans[k]) for k in ("deal", "group", "seat", "turn")
        ),
        "different evidence",
    )
    check(np.array_equal(ctrl["switch_kept"], ans["switch_keep"]), "wrong comparison")
    verify_cost = charge(d, ctrl["horizon"])
    plans = dict(
        joint=(req, gaps, nominated),
        switch=(
            np.where(broad, np.where(ctrl["switch_extend"], ctrl["horizon"], 1), 0),
            ctrl["selective"],
            ctrl["switch_extend"] & (ctrl["selective"] >= 0.016),
        ),
    )
    for k, q in (("forecast", 0.016), ("threshold", frozen["simple"]["cutoff"])):
        plans[k] = (
            old["forecasts_request"],
            old["forecasts_gap"],
            old["forecasts_gap"] >= q,
        )
    budgets = np.r_[ctrl["fixed-main_cost"].sum(0), ans["switch_cost"][:, 2:].sum(0)]
    check(np.array_equal(budgets, result["budget"]), "incorrect constraints")
    summary = {}
    for k, (requested, gap, ask) in plans.items():
        keep = ask & (gap >= 0.032)
        cost = charge(d, requested)
        total = np.column_stack([cost, cost + ask[:, None] * verify_cost, ask])
        w = total.sum(0)
        rep = result["methods"][k]
        for label, array in (
            ("request", requested),
            ("ask", ask),
            ("keep", keep),
            ("cost", total),
        ):
            check(np.array_equal(ans[k + "_" + label], array), "different " + label)
        check(
            np.allclose(ans[k + "_gap"], gap, atol=1e-12, rtol=0)
            and np.array_equal(w, rep["costs"])
            and rep["net"] == y[keep].sum()
            and rep["votes"] == keep.sum()
            and rep["rescues"] == (y[keep] > 0).sum()
            and rep["harms"] == (y[keep] < 0).sum()
            and rep["within_budget"] == bool((w <= budgets).all()),
            "metrics",
        )
        if k != "switch":
            contrast = rep["comparisons"]["switch"]
            delta = y * (keep.astype(float) - ctrl["switch_kept"])
            grouped = np.bincount(group, weights=delta)
            samples = (
                np.random.default_rng(9221).choice(grouped, (5000, len(grouped))).sum(1)
            )
            check(
                np.array_equal(
                    np.percentile(samples, [2.5, 97.5]), contrast["interval95"]
                )
                and contrast["net"] == delta.sum(),
                "incorrect uncertainty",
            )
        summary[k] = dict(
            net=int(y[keep].sum()),
            requests=int(ask.sum()),
            over=(w - budgets).clip(min=0).astype(int).tolist(),
        )
    audit = dict(
        study=digest(root / "result.json"),
        program=digest(Path(__file__)),
        pairs=n,
        truncated=int(partial.sum()),
        routes=summary,
    )
    (root / "audit.tmp").write_text(json.dumps(audit, indent=2) + "\n")
    (root / "audit.tmp").replace(root / "audit.json")
    print(audit)


if __name__ == "__main__":
    run(Path(sys.argv[1]))
