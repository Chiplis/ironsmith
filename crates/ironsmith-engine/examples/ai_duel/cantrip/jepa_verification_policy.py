"""Learn whether to accept the teacher, verify an alternative or simulate another turn."""

import numpy as np
from jepa_stopping import STAGES, MARGIN, require, observe, values

PRICES = np.repeat(np.r_[0.0, np.geomspace(0.001, 0.4, 17), 2.0], 9)
FEES = np.tile([0.0, 0.008, 0.016, 0.032, 0.064, 0.12, 0.25, 0.5, 1.1], 19)
LIMIT = 0.95


def design(z, mask):
    """Ridge projection shared by all costs and the two available actions."""
    a = z[mask]
    require(len(a) >= 30 and np.isfinite(a).all(), "too few examples")
    scale = a.std(0).clip(0.08)
    scale[0] = 1.0
    a = a / scale
    penalty = np.full(a.shape[1], max(25.0, 0.04 * len(a)))
    penalty[0] = 0.001
    proj = np.linalg.solve(a.T @ a + np.diag(penalty), a.T) / scale[:, None]
    return lambda y: proj @ y[mask]


def action(gap, alive, verify, further, price, fee):
    """Costs are estimates from the visible trajectory, never future counters."""
    require(
        np.isfinite(verify).all() and np.isfinite(further).all(), "invalid forecast"
    )
    q = verify[..., 0] - price * np.maximum(0.01, verify[..., 1]) - fee
    confirm = (gap >= MARGIN / 2) & (q > 0)
    wait = (
        further[..., 0]
        - price * np.maximum(0.01, further[..., 1])
        - fee * np.clip(further[..., 2], 0, 1)
    )
    go = alive & (wait > np.where(confirm, q, 0.0))
    return go, confirm & ~go


def decide(x, t, h, evaluator, rule):
    """A real first draw. In a menu, retain the candidate mask for the second draw."""
    s, z, alive = observe(x, t, h, evaluator)
    gap = s[:, 1:] - s[:, :1]
    if h == 9:
        return s, np.zeros(len(s), bool), gap >= MARGIN
    w = rule["stages"][str(h)]
    verify = z @ np.asarray(w["ask"])
    later = z @ np.asarray(w["more"])
    require(
        verify.shape == (*gap.shape, 2)
        and later.shape == (*gap.shape, 3)
        and 0 <= rule["price"] <= 2
        and 0 <= rule["fee"] <= 1.1,
        "bad model",
    )
    expand, ask = action(gap, alive, verify, later, rule["price"], rule["fee"])
    return s, expand.any(1), ask


def costs(p, idx, asked):
    """Charge one additional selective path for each request to verify."""
    n = len(idx)
    rows = np.arange(n)[:, None]
    first = p["work"][rows, idx]
    total = first + asked[:, :, None] * p["check"][:, None, :]
    return np.column_stack((first.sum(0), total.sum(0), asked.sum(0)))


def select(bills, utility, budget):
    permitted = np.flatnonzero((bills <= LIMIT * budget).all(1))
    require(len(permitted) > 0, "no feasible policy")
    return int(permitted[np.argmax(utility[permitted])])


def subset(p, m):
    return {k: p[k][m] for k in ("work", "check", "gaps")}


def learn(p):
    """Out-of-fold continuation targets for three actions at each simulated checkpoint."""
    folds = p["group"] % 4
    training = p["allowed"] & (folds != 0)
    cal = p["allowed"] & (folds == 0)
    g = p["group"][training]
    require(len(np.unique(g)) >= 8 and cal.any(), "not enough groups")
    fold = np.unique(g, return_inverse=True)[1].reshape(-1) % 4
    r = subset(p, training)
    cr = subset(p, cal)
    n = len(fold)
    normal = r["work"][:, STAGES.index(5)].mean(0)
    cost = (r["work"] / normal).mean(2)
    verify = (r["check"] / normal).mean(1)
    reward = r["gaps"][:, -1] - MARGIN
    rows = np.arange(n)[:, None]
    # At the last checkpoint request a second sample only if the full margin was reached.
    last = len(STAGES) - 1
    idx = np.full((4, n, len(PRICES)), last, dtype=np.int16)
    tickets = np.broadcast_to(reward[None, :, None] >= 0, idx.shape).copy()
    ci = np.full((len(cr["gaps"]), len(PRICES)), last, dtype=np.int16)
    asks = np.broadcast_to(cr["gaps"][:, -1, None] >= MARGIN, ci.shape).copy()
    weights = {}
    for k in reversed(range(last)):
        z = p["features"][k][training]
        good = p["valid"][k][training]

        def regress(mask, suffix, requested):
            proj = design(z, mask)
            immediate = proj(np.column_stack((reward, verify)))
            future_gain = proj(requested * reward[:, None])
            future_cost = proj(
                cost[rows, suffix] - cost[:, k, None] + requested * verify[:, None]
            )
            future_asks = proj(requested.astype(float))
            return immediate, (future_gain, future_cost, future_asks)

        def apply(features, gaps, eligible, current, later):
            confirm = features @ current
            predicted = np.stack([features @ w for w in later], axis=2)
            return action(
                gaps[:, k, None],
                eligible[:, None],
                confirm[:, None],
                predicted,
                PRICES,
                FEES,
            )

        # Each training group receives the suffix decisions of a policy fitted on other groups.
        w = regress(
            np.ones(n, bool), idx[fold, np.arange(n)], tickets[fold, np.arange(n)]
        )
        weights[str(STAGES[k])] = w
        go, issue = apply(p["features"][k][cal], cr["gaps"], p["valid"][k][cal], *w)
        ci[~go] = k
        asks[~go] = issue[~go]
        for j in range(4):
            w = regress(fold != j, idx[j], tickets[j])
            go, issue = apply(z, r["gaps"], good, *w)
            idx[j][~go] = k
            tickets[j][~go] = issue[~go]

    bills = costs(cr, ci, asks)
    budget = p["budget"]
    utility = (asks * (cr["gaps"][:, -1, None] - MARGIN)).sum(0)
    j = select(bills, utility, budget)
    return dict(
        price=float(PRICES[j]),
        fee=float(FEES[j]),
        stages={
            h: dict(
                ask=now.tolist(),
                more=np.column_stack([v[:, j] for v in future]).tolist(),
            )
            for h, (now, future) in weights.items()
        },
        calibration=dict(
            selected=j,
            budget=budget.tolist(),
            work=bills.tolist(),
            utility=utility.tolist(),
            trained=int(training.sum()),
            held=int(cal.sum()),
        ),
    )


def apply_policy(d, allowed, evaluator, rule, cap=160):
    x, t = d["x"], d["end"]
    ok = (d["cost"].cumsum(2).max(1) <= cap).sum(1)
    n = len(ok)
    request = np.zeros(n, int)
    used = np.zeros(n, int)
    ask = np.zeros(n, bool)
    gap = np.zeros(n)
    active = allowed.copy()
    for h in STAGES:
        ids = np.flatnonzero(active)
        if not len(ids):
            break
        request[ids] = h
        used[ids] = np.minimum(ok[ids], h)
        active[ids] = False
        valid = ids[ok[ids] >= h]
        if len(valid):
            s, go, mask = decide(x[valid, :, :h], t[valid, :, :h], h, evaluator, rule)
            gap[valid] = s[:, 1] - s[:, 0]
            ask[valid] = mask[:, 0]
            active[valid] = go
    require(not active.any(), "unfinished choices")
    truncated = used < request
    # No learned continuation on a truncated request. Ask only on full-margin evidence.
    for h in range(9):
        m = truncated & (used == h)
        if m.any():
            if h:
                s = values(x[m], t[m], h, evaluator)
                gap[m] = s[:, 1] - s[:, 0]
            else:
                gap[m] = 0
            ask[m] = gap[m] >= MARGIN
    return dict(
        request=request, used=used, gap=gap, ask=ask, keep=ask & (gap >= MARGIN)
    )
