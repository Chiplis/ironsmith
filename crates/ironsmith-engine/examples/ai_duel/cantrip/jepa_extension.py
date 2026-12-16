"""Choose whether to extend a sampled turn sequence from three to nine boundaries."""

import numpy as np
from jepa_path_screen import continue_menu
from jepa_path_value import inputs, score
from jepa_reversal import logistic, sigmoid

SHORT = 3
LONG = 9
MARGIN = 0.032
BUDGET = 0.95


def work(end, cost, h):
    """Count active branch turns and actual recorded option menus, not CPU time."""
    active = np.ones(end.shape, dtype=bool)
    active[:, :, 1:] = ~end[:, :, :-1]
    horizon = np.broadcast_to(np.asarray(h), (len(end),))
    if not np.isin(horizon, [1, 3, 5, 9]).all() or np.max(horizon) > end.shape[2]:
        raise ValueError("invalid budget horizon")
    used = np.arange(end.shape[2])[None, None, :] < horizon[:, None, None]
    branches = (cost * used).sum(2)
    return np.column_stack(
        (
            (active & used).sum((1, 2)),
            branches.sum(1),
            (branches.max(1) > 160).astype(int),
        )
    )


def features(x, end, short):
    """Separate rows per candidate, relative to v115. No later boundary may enter."""
    v, t = inputs(x, end, SHORT)
    if short["depth"] != SHORT:
        raise ValueError("wrong shallow model")
    delta = v[:, 1:] - v[:, :1]
    m = delta.shape[1]
    prediction = score(v, t, short)
    gap = prediction[:, 1:] - prediction[:, :1]
    signed = np.arcsinh(delta / 0.025)
    scale = np.arcsinh(gap / 0.025)
    initial = np.broadcast_to(v[:, :1, -1].mean(2), gap.shape)
    last = v[:, 1:, -1].mean(2)
    parts = [
        np.ones_like(gap),
        scale,
        abs(scale),
        gap >= MARGIN,
        abs(np.arcsinh((gap - MARGIN) / 0.025)),
        np.abs(2 * initial - 1),
        np.abs(2 * last - 1),
        initial,
        last,
        np.broadcast_to(t[:, :1, -1], gap.shape),
        t[:, 1:, -1],
        np.log1p(np.ptp(delta.mean(3), axis=2) / 0.025),
        np.log1p(np.ptp(delta[:, :, -1], axis=2) / 0.025),
        (abs(delta) <= 1e-6).all((2, 3)),
        (delta > MARGIN).mean((2, 3)),
        (delta < 0).mean((2, 3)),
    ]
    flat = signed.reshape(len(x), m, -1)
    return np.concatenate([np.stack(parts, axis=2), flat, np.abs(flat)], axis=2)


def relevance(x, end, short, weights):
    z = features(x, end, short)
    w = np.asarray(weights)
    if w.shape != (z.shape[2],) or not np.isfinite(w).all():
        raise ValueError("wrong controller")
    # Continue the entire menu if even one option might change the decision.
    prob = sigmoid(z @ w)
    pair_finished = end[:, 1:, SHORT - 1] & end[:, :1, SHORT - 1]
    return np.where(pair_finished, -1.0, prob).max(1)


def horizon(x, end, plan):
    if not 0 <= plan["cutoff"] <= 1:
        raise ValueError("invalid cutoff")
    alive = continue_menu(x, end, "tied")
    need = relevance(x, end, plan["short"], plan["weights"]) >= plan["cutoff"]
    return np.where(alive, np.where(need, LONG, SHORT), 1)


def evaluate(x, end, plan):
    h = horizon(x, end, plan)
    scores = np.zeros(x.shape[:2], dtype=float)
    for depth in (1, SHORT, LONG):
        k = h == depth
        if not k.any():
            continue
        if depth == 1:
            # A stopped menu is a tie. Keep the original action.
            scores[k] = x[k, 0, 0, 0, None]
        else:
            model = plan["short" if depth == SHORT else "long"]
            if model["depth"] != depth:
                raise ValueError("wrong forecast model")
            scores[k] = score(x[k, :, :depth], end[k, :, :depth], model)
    return h, scores


def threshold(p, minimum, maximum, control):
    """Maximize extended coverage while budgeting BOTH advances and menu counts."""
    keep = p >= 0
    base = minimum[:, :2].sum(0)
    gain = (maximum - minimum)[:, :2]
    budget = BUDGET * control[:, :2].sum(0)
    if np.any(base > budget) or np.any(gain < 0):
        raise ValueError("impossible work target")
    order = np.argsort(-p[keep], kind="stable")
    values = p[keep][order]
    if not len(values):
        raise ValueError("empty calibration")
    costs = base + gain[keep][order].cumsum(0)
    # Tied scores always get the same decision.
    ends = np.r_[values[:-1] != values[1:], True]
    ok = np.where(ends & (costs <= budget).all(1))[0]
    if not len(ok):
        raise ValueError("no affordable group")
    i = ok[-1]
    return float(values[i]), dict(
        budget=budget.tolist(),
        base=base.tolist(),
        used=costs[i].tolist(),
        extended=int(i + 1),
        eligible=len(values),
    )


def fit_controller(x, end, cost, calibration, short, long):
    """Fit whether deeper search would reverse the shallow decision, then budget."""
    if (
        x.shape[1] != 2
        or calibration.shape != (len(x),)
        or calibration.dtype != np.bool_
        or not calibration.any()
    ):
        raise ValueError("need calibration and paired menus")
    if long["depth"] != LONG:
        raise ValueError("wrong depth")
    a = score(x, end, short)
    b = score(x, end, long)
    flip = ((a[:, 1] - a[:, 0]) >= MARGIN) != ((b[:, 1] - b[:, 0]) >= MARGIN)
    continue1 = continue_menu(x, end, "tied")
    fit = ~calibration & continue1 & ~end[:, :, SHORT - 1].all(1)
    z = features(x, end, short)[:, 0]
    if len(np.unique(flip[fit])) != 2:
        raise ValueError("no fit cases")
    w = logistic(
        z[fit], flip[fit].astype(float), np.r_[0.1, np.full(z.shape[1] - 1, 4.0)]
    )
    keep = continue1[calibration]
    p = relevance(x[calibration], end[calibration], short, w)
    p[~keep] = -1
    cheap = work(end[calibration], cost[calibration], np.where(keep, SHORT, 1))
    deep = work(end[calibration], cost[calibration], np.where(keep, LONG, 1))
    ref = work(end[calibration], cost[calibration], 5)
    cutoff, stats = threshold(p, cheap, deep, ref)
    return dict(
        short=short,
        long=long,
        weights=w.tolist(),
        cutoff=cutoff,
        fit_count=int(fit.sum()),
        fit_flips=int(flip[fit].sum()),
        calibration=stats,
    )
