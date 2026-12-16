"""Route a sampled menu to deep search using only its first boundary."""

import numpy as np

from jepa_extension import work, MARGIN, evaluate
from jepa_path_screen import features, pairs, TOL
from jepa_reversal import logistic, sigmoid

BUDGET = 0.95
RULES = ("rescue", "switch", "guide")


def design(x, t):
    """Expected benefit and cost are predictions made before any extension."""
    v, e = pairs(x, t)
    a, b = v.mean(axis=2).T
    return np.column_stack(
        (
            features(v),
            np.minimum(a, 1 - a) * 2,
            np.minimum(b, 1 - b) * 2,
            np.abs(a - b),
            np.arcsinh((b - a) / 0.025),
            np.abs(np.arcsinh((b - a) / 0.025)),
            np.ptp(v, axis=2).mean(1),
            np.abs(1 - a - b),
        )
    )


def priorities(x, t, policy):
    v, e = pairs(x, t)
    rule = policy["rule"]
    if rule == "guide":
        q = v[:, 1, 0] - v[:, 0, 0]
    elif rule in ("rescue", "switch"):
        z = design(x, t)
        w = np.asarray(policy["w"], float)
        c = np.asarray(policy["cost"], float)
        if (
            w.shape != (z.shape[1],)
            or c.shape != w.shape
            or not np.isfinite([w, c]).all()
        ):
            raise ValueError("invalid allocation weights")
        # Cost forecasts are relative to the mean. Bound extrapolation.
        q = sigmoid(z @ w) / (z @ c).clip(0.25, 2.0)
    else:
        raise ValueError("unknown rule")
    return q.reshape(len(e), -1)


def priority(x, t, policy):
    return priorities(x, t, policy).max(1)


def extend(x, t, policy):
    """Shared comparison. A terminal branch always gets a complete comparison."""
    cutoff = policy["cutoff"]
    if not np.isfinite(cutoff):
        raise ValueError("invalid threshold")
    v, end = pairs(x, t)
    # A tied option cannot lend its score to a different, ineligible move.
    distinct = (np.abs(v[:, 0] - v[:, 1]) > TOL).any(1).reshape(len(end), -1)
    high = priorities(x, t, policy) >= cutoff
    gate = policy.get("gate", "joint")
    if gate == "legacy":
        # Only for reconstructing the original switch-9 experiment.
        return end.any(1) | (distinct.any(1) & high.any(1))
    if gate != "joint":
        raise ValueError("unrecognized comparison")
    return end.any(1) | (distinct & high).any(1)


def calibrate(pred, admitted, must, possible, cheap, full, ref):
    """Maximize the affordable prefix, charging for *every* root preview."""
    budget = BUDGET * ref.sum(0)
    if (
        not np.all(must <= admitted)
        or (must & possible).any()
        or not np.all(possible <= admitted)
        or np.any(cheap > full)
    ):
        raise ValueError("inconsistent work")
    initial = np.where(must[:, None], full, cheap * admitted[:, None]).sum(0)
    ids = np.flatnonzero(possible)
    order = ids[np.argsort(-pred[ids], kind="stable")]
    ascending = (full - cheap)[order].cumsum(0) + initial
    p = pred[order]
    ok = np.flatnonzero(np.r_[p[:-1] != p[1:], True] & (ascending <= budget).all(1))
    if not len(ok):
        raise ValueError("no affordable extensions")
    i = int(ok[-1])
    return float(p[i]), dict(
        previews=int(admitted.sum()),
        mandatory=int(must.sum()),
        extended=i + 1,
        available=len(ids),
        base=initial.tolist(),
        used=ascending[i].tolist(),
        budget=budget.tolist(),
    )


def train(d, main, admitted, teacher, gap, rule):
    x, t, c = d["x"], d["end"], d["cost"]
    if x.shape[1] != 2 or not np.all(main <= admitted):
        raise ValueError("invalid training pairs")
    cal = d["group"] % 4 == 0
    h, _ = evaluate(x, t, teacher)
    terminal = t[:, :, 0].any(1)
    need = admitted & (h > 1) & ~terminal
    fit = need & ~cal
    cheap = work(t, c, 1)[:, :2]
    full = work(t, c, h)[:, :2]
    ref = work(t, c, 5)[:, :2] * main[:, None]
    policy = dict(rule=rule)
    if rule != "guide":
        # Switch uses the teacher forecast alone. Rescue additionally requires a
        # recorded loss to become a win. Neither target sees the check split.
        target = gap >= MARGIN
        if rule == "rescue":
            target = target & ((d["y"][:, 1] - d["y"][:, 0]) == 1)
        z = design(x, t)[fit]
        ridge = np.r_[0.1, np.full(z.shape[1] - 1, 6.0)]
        w = logistic(z, target[fit], ridge)
        resource = (full - cheap)[fit]
        relative = (resource / resource.mean(0)).mean(1)
        coef = np.linalg.solve(z.T @ z + np.diag(ridge), z.T @ relative)
        policy.update(
            w=w.tolist(),
            cost=coef.tolist(),
            trained=int(fit.sum()),
            positive=int(target[fit].sum()),
        )
    q = priority(x[cal], t[cal], policy)
    cutoff, report = calibrate(
        q,
        admitted[cal],
        (admitted & terminal)[cal],
        need[cal],
        cheap[cal],
        full[cal],
        ref[cal],
    )
    policy.update(cutoff=cutoff, calibration=report)
    used = (
        np.where(extend(x[cal], t[cal], policy)[:, None], full[cal], cheap[cal])
        * admitted[cal, None]
    )
    if not np.array_equal(used.sum(0), report["used"]):
        raise ValueError("incorrect cutoff")
    return policy
