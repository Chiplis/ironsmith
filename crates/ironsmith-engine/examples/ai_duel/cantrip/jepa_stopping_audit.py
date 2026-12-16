"""Reconstruct all timing, cost, and voting decisions on held-out training pairs."""

from pathlib import Path
import json, sys
import numpy as np
from jepa_frontier import check, load, digest


def prefix(x, t, n, model):
    w = np.array(model[str(n)]["weights"])
    # Terminal menus use only the last boundary for every option.
    w = np.exp(w - w.max())
    a = t[:, :, n - 1]
    x = x[:, :, :n].astype(float)
    v = (x * w).sum((2, 3)) / w.sum()
    ended = a.any(1)
    v[ended] = (x[ended, :, -1] * w[-1]).sum(2) / w[-1].sum()
    v = np.where(a, x[:, :, -1, 0], v)
    return v[:, 0], v[:, 1]


def again(x, t, h, model, rule):
    a, b = prefix(x, t, h, model)
    d = b - a
    dv = x[:, 1, :h].astype(float) - x[:, 0, :h].astype(float)
    past = dv.mean(2)
    old, last = past[:, 0], past[:, -1]
    recent = dv[:, -1]
    u = d - 0.032
    yes = u >= 0
    end = t[:, :, h - 1]
    gone = end.all(1) | (end[:, 0] & (a == 1)) | (end[:, 1] & (b == 0))
    z = np.column_stack(
        (
            np.ones(len(a)),
            yes,
            abs(dv).max((1, 2)) <= 1e-6,
            a,
            b,
            abs(2 * a - 1),
            abs(2 * b - 1),
            4 * a * (1 - a),
            4 * b * (1 - b),
            d,
            abs(d),
            np.tanh(10 * d),
            np.tanh(40 * d),
            np.tanh(24 * u),
            np.exp(-12 * abs(u)),
            np.exp(-50 * abs(u)),
            np.arcsinh(30 * d),
            abs(np.arcsinh(30 * d)),
            np.arcsinh(30 * last),
            np.arcsinh(30 * old),
            np.arcsinh(30 * (last - old)),
            np.arcsinh(30 * abs(last - old)),
            np.arcsinh(30 * np.ptp(recent, axis=1)),
            np.arcsinh(30 * np.ptp(past, axis=1)),
            (past >= 0.032).mean(1),
            (past < -0.032).mean(1),
            recent.min(1) > 0,
            recent.max(1) < 0,
            end,
            np.column_stack(
                (
                    a,
                    b,
                    abs(2 * a - 1),
                    np.tanh(12 * abs(u)),
                    np.exp(-20 * abs(u)),
                    np.ptp(recent, axis=1),
                    last,
                    old,
                    abs(last - old),
                )
            )
            * yes[:, None],
        )
    )
    net, cost = (z @ rule["stages"][str(h)]["weights"]).T
    return ~gone & (net > rule["price"] * np.maximum(rule["minimum"], cost))


def charge(d, h):
    steps = np.arange(9)[None, None, :] < h[:, None, None]
    live = np.concatenate(
        [np.ones_like(d["end"][:, :, :1]), ~d["end"][:, :, :8]], axis=2
    )
    return np.column_stack(
        ((live & steps).sum((1, 2)), (d["cost"] * steps).sum((1, 2)))
    )


def run(a):
    f = a / "stopping"
    m = load(f / "result.json")
    for k, file in [
        ("plan", "settings.json"),
        ("weights", "weights/settings.json"),
        ("data", "predictions.npz"),
        ("control", "../triage/predictions.npz"),
    ]:
        check(m[k] == digest(f / file), "changed evidence " + k)
    plan = load(f / "settings.json")
    for k, h in plan["inputs"].items():
        check(digest(a / k) == h, "changed input " + k)
    for k, h in plan["sources"].items():
        check(digest(f.parent / "v70" / k) == h, "changed source " + k)
    saved = load(f / "weights/settings.json")
    check(saved["plan"] == m["plan"], "changed study")
    parts = load(a / "long-paths/result.json")["parts"]
    data = []
    for i in range(24, 38):
        p = a / "long-paths" / f"{i:03}.npz"
        check(digest(p) == parts[i]["sha"], "changed input")
        with np.load(p, allow_pickle=False) as z:
            data.append(dict(z))
    d = {k: np.concatenate([q[k] for q in data]) for k in data[0]}
    with np.load(f / "predictions.npz", allow_pickle=False) as z:
        r = dict(z)
    with np.load(a / "triage/predictions.npz", allow_pickle=False) as z:
        ref = dict(z)
    with np.load(a / "breadth/moves.npz", allow_pickle=False) as z:
        valid = z["admitted"][4215:]
        check(np.array_equal(r["allowed"], valid), "different menu")
    x, t, g = d["x"], d["end"], d["group"]
    y = d["y"][:, 1] - d["y"][:, 0]
    check(
        np.array_equal(y, r["gain"]) and np.array_equal(y, ref["y"]), "label mismatch"
    )
    for key in ("deal", "seat", "turn", "group"):
        check(
            np.array_equal(r[key], d[key]) and np.array_equal(ref[key], d[key]),
            "row mismatch",
        )
    evaluator = saved["evaluator"]
    controller = load(a / "extension/weights/settings.json")["model"]
    five = load(a / "path-fit-38/weights/settings.json")["models"]["static-5"]
    for k in range(1, 10):
        original = (
            controller["short"] if k <= 3 else five if k <= 5 else controller["long"]
        )
        check(
            evaluator[str(k)]["weights"] == original["weights"][:k],
            "wrong static evaluator",
        )
    ids = np.unique(g, return_inverse=True)[1].reshape(-1)
    advisory = charge(d, ref["horizon"])

    def tally(cost, need):
        # Reusing the same trajectory a second time estimates exposure, not CPU or votes.
        proxy = cost + need[:, None] * advisory
        return dict(
            requests=int(need.sum()),
            turns=int(cost[:, 0].sum()),
            prompts=int(cost[:, 1].sum()),
            proxy_turns=int(proxy[:, 0].sum()),
            proxy_prompts=int(proxy[:, 1].sum()),
        )

    tables = dict(
        switch=tally(
            ref["switch_cost"], ref["switch_extend"] & (ref["selective"] >= 0.016)
        )
    )
    for name, row in m["methods"].items():
        rule = saved["rules"][name.split("-")[0]]
        cal = rule["calibration"]
        ok = (np.array(cal["curve"]) <= 0.95 * np.array(cal["reference"])).all(1)
        check(
            np.flatnonzero(ok)[0] == cal["selected"]
            and rule["price"] == cal["prices"][cal["selected"]],
            "bad price",
        )
        limit = 10**6 if name.endswith("uncapped") else 160
        n = (d["cost"].cumsum(2).max(1) <= limit).sum(1)
        request = valid.astype(int)
        for h, next_h in zip([1, 2, 3, 5, 7], [2, 3, 5, 7, 9]):
            potential = (request == h) & (n >= h)
            request[potential & again(x, t, h, evaluator, rule)] = next_h
        used = np.minimum(n, request)
        gap = np.zeros(len(y))
        for h in np.unique(used):
            if h:
                ix = used == h
                lo, hi = prefix(x[ix], t[ix], h, evaluator)
                gap[ix] = hi - lo
        votes = gap >= 0.032
        work = charge(d, request)
        for k, arr in (
            ("used", used),
            ("request", request),
            ("cost", work),
            ("keep", votes),
        ):
            check(np.array_equal(r[name + "_" + k], arr), "wrong " + name + " " + k)
        check(
            np.allclose(r[name + "_gap"], gap, atol=1e-12, rtol=0)
            and np.array_equal(work.sum(0), [row["turns"], row["prompts"]])
            and int(y[votes].sum()) == row["net"]
            and int((y[votes] > 0).sum()) == row["rescues"]
            and int((y[votes] < 0).sum()) == row["harms"]
            and row["within_budget"] == bool((work.sum(0) <= m["budget"]).all()),
            "metrics",
        )
        diff = y * (votes.astype(float) - ref["switch_kept"])
        interval = row["comparisons"]["switch"]
        totals = np.bincount(ids, weights=diff)
        samples = np.random.default_rng(9221).choice(totals, (5000, len(totals))).sum(1)
        check(
            np.array_equal(np.quantile(samples, [0.025, 0.975]), interval["interval95"])
            and interval["delta"] == diff.sum(),
            "bootstrap",
        )
        tables[name] = tally(work, gap >= 0.016)
    proof = dict(
        study=digest(f / "result.json"),
        program=digest(Path(__file__)),
        pairs=len(y),
        groups=len(np.unique(g)),
        verification=tables,
        assumption="The proxy charges one more selective rollout on the same trajectory per first gap of at least 0.016. This does not model the outcome or cost of a fresh draw.",
    )
    (f / "audit.tmp").write_text(json.dumps(proof, indent=2) + "\n")
    (f / "audit.tmp").replace(f / "audit.json")
    print(proof["verification"])


if __name__ == "__main__":
    run(Path(sys.argv[1]))
