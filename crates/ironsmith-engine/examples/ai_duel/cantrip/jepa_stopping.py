"""Learn the value of one more search step from paired counterfactual trajectories."""

import numpy as np
from jepa_path_value import inputs, score

STAGES = (1, 2, 3, 5, 7, 9)
MARGIN = 0.032
SHARE = 0.95
PRICES = np.r_[0.0, np.geomspace(0.0001, 0.5, 49), 2.0]
RULES = ("outcomes", "forecasts")


def require(cond, msg):
    if not cond:
        raise ValueError(msg)


def pools(short, five, long):
    """Freeze the evaluator. Renormalize the nearest larger static model on partial paths."""
    result = {}
    for h in range(1, 10):
        cfg = short if h <= 3 else five if h <= 5 else long
        w = np.array(cfg["weights"], float)
        require(
            cfg["depth"] == (3 if h <= 3 else 5 if h <= 5 else 9)
            and cfg["adaptive"] is False
            and w.shape == (cfg["depth"], 3)
            and np.isfinite(w).all(),
            "expected a static evaluator",
        )
        result[str(h)] = dict(weights=w[:h].tolist(), adaptive=False, depth=h)
    return result


def values(x, t, h, evaluator):
    return score(x, t, evaluator[str(h)])


def observe(x, t, h, evaluator):
    """One row per rival. Inputs stop at this checkpoint even during training."""
    require(h in STAGES, "unsupported depth")
    a, terminal = inputs(x, t, h)
    estimate = values(a, terminal, h, evaluator)
    if h == STAGES[-1]:
        return estimate, None, None
    n, m = a.shape[:2]
    # A terminal parent makes pooling use the last boundary for the whole menu.
    v = a[:, :, h - 1]
    p = estimate[:, 0:1]
    q = estimate[:, 1:]
    diff = q - p
    recent = v[:, 1:] - v[:, :1]
    start = a[:, 1:, 0] - a[:, :1, 0]
    avg = recent.mean(2)
    first = start.mean(2)
    delta = a[:, 1:] - a[:, :1]
    forecast = delta.mean(3)
    base = np.broadcast_to(p, q.shape)
    sign = diff >= MARGIN
    final = terminal[:, :, -1]
    decided = (
        (final[:, :1] & final[:, 1:])
        | (final[:, :1] & (p == 1))
        | (final[:, 1:] & (q == 0))
    )
    tied = np.max(abs(delta), axis=(2, 3)) <= 1e-6
    risk = diff - MARGIN
    # Smooth bounded features shared across the entire card catalogue.
    z = [
        np.ones_like(q),
        sign,
        tied,
        base,
        q,
        abs(2 * base - 1),
        abs(2 * q - 1),
        4 * base * (1 - base),
        4 * q * (1 - q),
        diff,
        abs(diff),
        np.tanh(10 * diff),
        np.tanh(40 * diff),
        np.tanh(24 * risk),
        np.exp(-abs(risk) * 12),
        np.exp(-abs(risk) * 50),
        np.arcsinh(30 * diff),
        abs(np.arcsinh(30 * diff)),
        np.arcsinh(30 * avg),
        np.arcsinh(30 * first),
        np.arcsinh(30 * (avg - first)),
        np.arcsinh(30 * abs(avg - first)),
        np.arcsinh(30 * np.ptp(recent, axis=2)),
        np.arcsinh(30 * np.ptp(forecast, axis=2)),
        (forecast >= MARGIN).mean(2),
        (forecast < -MARGIN).mean(2),
        (recent > 0).all(2),
        (recent < 0).all(2),
        np.broadcast_to(final[:, :1], q.shape),
        final[:, 1:],
    ]
    # In a declined comparison only missing an improvement costs a vote.
    # Once accepted, continued search can also retract a mistaken vote.
    for item in (
        base,
        q,
        abs(2 * base - 1),
        np.tanh(12 * abs(risk)),
        np.exp(-abs(risk) * 20),
        np.ptp(recent, axis=2),
        avg,
        first,
        abs(avg - first),
    ):
        z.append(item * sign)
    z = np.stack(z, 2)
    require(z.shape[:2] == (n, m - 1) and np.isfinite(z).all(), "invalid observations")
    return estimate, z, ~decided


def choose_depth(x, t, h, evaluator, rule):
    """Shared search keeps all moves at equal depth until every rival would stop."""
    estimate, z, eligible = observe(x, t, h, evaluator)
    if z is None:
        return estimate, np.zeros(len(estimate), bool)
    w = np.asarray(rule["stages"][str(h)]["weights"])
    require(
        w.shape == (z.shape[2], 2)
        and np.isfinite(w).all()
        and 0 <= rule["price"] <= 2
        and 0 < rule["minimum"] < 1,
        "invalid stop parameters",
    )
    out = z @ w
    benefit = out[:, :, 0] - rule["price"] * np.maximum(out[:, :, 1], rule["minimum"])
    return estimate, (eligible & (benefit > 0)).any(1)


def resources(end, cost):
    require(
        end.shape == cost.shape
        and end.ndim == 3
        and end.shape[1:] == (2, 9)
        and (cost >= 0).all(),
        "invalid work",
    )
    turns = np.ones_like(end, dtype=int)
    turns[:, :, 1:] = ~end[:, :, :-1]
    return np.stack(
        [v.sum(1).cumsum(1)[:, np.array(STAGES) - 1] for v in (turns, cost)], 2
    )


def prepare(d, allowed, main, evaluator):
    x, t = d["x"], d["end"]
    require(
        x.shape[1:] == (2, 9, 3)
        and allowed.shape == main.shape == (len(x),)
        and allowed.dtype == main.dtype == bool
        and np.all(main <= allowed),
        "invalid menus",
    )
    stages = [observe(x, t, h, evaluator) for h in STAGES]
    gaps = np.column_stack([v[:, 1] - v[:, 0] for v, _, _ in stages])
    work = resources(t, d["cost"])
    return dict(
        allowed=allowed,
        main=main,
        group=d["group"],
        gaps=gaps,
        work=work,
        reference=work[:, STAGES.index(5)] * main[:, None],
        features=[z[:, 0] for _, z, _ in stages[:-1]],
        valid=[e[:, 0] for _, _, e in stages[:-1]],
    )


def ridge(z, valid, benefit, expense):
    """Fit a forecast of both benefit and extra work at every candidate price."""
    require(valid.sum() >= 30, "insufficient decisions")
    x = z[valid]
    scale = x.std(0).clip(0.08)
    scale[0] = 1
    design = x / scale
    # Shrink the small sample of changed results toward the shared mean.
    penalty = np.full(x.shape[1], max(25, len(x) * 0.04))
    penalty[0] = 0.001
    rhs = np.column_stack((benefit[valid], expense[valid]))
    w = (
        np.linalg.solve(design.T @ design + np.diag(penalty), design.T @ rhs)
        / scale[:, None]
    )
    require(np.isfinite(w).all(), "singular continuation estimate")
    return np.stack(np.split(w, 2, axis=1), axis=2)


def step(z, valid, w, minimum):
    b = z @ w[:, :, 0]
    c = np.maximum(z @ w[:, :, 1], minimum)
    return valid[:, None] & (b > PRICES * c)


def learn(p, reward):
    """Backward induction with held-out suffix decisions grouped by matchup."""
    require(
        reward.shape == (len(p["group"]),)
        and np.isfinite(reward).all()
        and (abs(reward) <= 1).all(),
        "bad rewards",
    )
    cal = p["group"] % 4 == 0
    fit = p["allowed"] & ~cal
    fold = np.unique(p["group"][fit], return_inverse=True)[1].reshape(-1) % 4
    require(
        len(np.unique(p["group"][fit])) >= 8 and cal.any(),
        "insufficient matchup groups",
    )
    arms = []
    vote = p["gaps"][fit] >= MARGIN
    pay = vote * (reward[fit, None] - MARGIN)
    resource = p["work"][fit]
    scale = resource[:, STAGES.index(5)].mean(0)
    expense = (resource / scale).mean(2)
    minimum = 0.5 / scale[0]
    rows = np.arange(len(fold))[:, None]
    # Each fold has its own stopping sequence learned without that fold.
    # The fifth sequence uses the independently selected fold suffixes as labels.
    stop = np.full((4, len(fold), len(PRICES)), len(STAGES) - 1, dtype=np.int16)
    for k in reversed(range(len(STAGES) - 1)):
        z = p["features"][k][fit]
        good = p["valid"][k][fit]
        chosen = stop[fold, np.arange(len(fold))]

        def target(idx):
            return (
                pay[rows, idx] - pay[:, k, None],
                expense[rows, idx] - expense[:, k, None],
            )

        model = ridge(z, good, *target(chosen))
        arms.append(model)
        for j in range(4):
            w = ridge(z, good & (fold != j), *target(stop[j]))
            go = step(z, good, w, minimum)
            stop[j][~go] = k
    arms.reverse()
    # Charge every preview. Calibration has no access to rewards.
    active = cal & p["allowed"]
    index = np.full((active.sum(), len(PRICES)), len(STAGES) - 1, dtype=int)
    for k in reversed(range(len(arms))):
        go = step(p["features"][k][active], p["valid"][k][active], arms[k], minimum)
        index[~go] = k
    used = p["work"][active][np.arange(active.sum())[:, None], index].sum(0)
    budget = p["reference"][cal].sum(0)
    ok = np.flatnonzero((used <= SHARE * budget).all(1))
    require(len(ok) > 0, "no affordable policy")
    j = int(ok[0])
    return dict(
        price=float(PRICES[j]),
        minimum=float(minimum),
        stages={
            str(h): dict(weights=w[:, j].tolist())
            for h, w in zip(STAGES[:-1], arms, strict=True)
        },
        calibration=dict(
            used=used[j].tolist(),
            reference=budget.tolist(),
            prices=PRICES.tolist(),
            curve=used.tolist(),
            selected=j,
            fit=int(fit.sum()),
            held=int(active.sum()),
        ),
    )


def run_policy(d, allowed, evaluator, model, cap=160):
    """At a cap use the deepest *completed* common prefix, including partial stages."""
    x, t, c = d["x"], d["end"], d["cost"]
    n = len(x)
    budget = (c.cumsum(2).max(1) <= cap).sum(1)
    active = allowed.copy()
    request = np.zeros(n, int)
    used = np.zeros(n, int)
    gap = np.zeros(n)
    for h in STAGES:
        rows = np.flatnonzero(active)
        if not len(rows):
            break
        request[rows] = h
        used[rows] = np.minimum(h, budget[rows])
        ok = rows[budget[rows] >= h]
        active[rows] = False
        if len(ok):
            s, more = choose_depth(x[ok, :, :h], t[ok, :, :h], h, evaluator, model)
            gap[ok] = s[:, 1] - s[:, 0]
            active[ok] = more
    require(not active.any(), "incomplete schedule")
    for h in range(9):
        ids = (request > used) & (used == h)
        if ids.any():
            if h:
                s = values(x[ids], t[ids], h, evaluator)
                gap[ids] = s[:, 1] - s[:, 0]
            else:
                gap[ids] = 0
    # Charge all work through the requested stage even if a branch was cut short.
    costs = resources(t, c)
    bill = np.zeros((n, 2), int)
    for k, h in enumerate(STAGES):
        mask = request == h
        bill[mask] = costs[mask, k]
    return dict(gap=gap, request=request, used=used, cost=bill, keep=gap >= MARGIN)
