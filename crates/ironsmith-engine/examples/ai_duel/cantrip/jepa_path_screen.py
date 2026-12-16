"""Screen sampled menus after the first completed turn, before requesting deeper play."""

import numpy as np
from jepa_path_value import inputs

TOL = 1e-6
FLOOR = 0.016


def features(x):
    """One row per alternative. Positive changes favor the alternative."""
    a, b = x[:, 0], x[:, 1]
    diff = b - a
    scaled = np.arcsinh(diff / 0.025)
    return np.column_stack(
        [
            np.ones(len(x)),
            scaled,
            np.abs(scaled),
            np.tanh(diff / 0.01),
            np.log1p(np.ptp(diff, axis=1) / 0.02),
            (np.abs(diff) <= TOL).all(1),
            a.mean(1),
            np.abs(2 * a.mean(1) - 1),
            np.ptp(a, axis=1),
            np.ptp(b, axis=1),
            (diff > 0).all(1),
            (diff < 0).all(1),
        ]
    )


def pairs(x, t):
    v, end = inputs(x, t, 1)
    n, m = v.shape[:2]
    first = v[:, :, 0]
    u = np.broadcast_to(first[:, :1], (n, m - 1, 3))
    return np.stack([u, first[:, 1:]], axis=2).reshape(-1, 2, 3), end[:, :, 0]


def continue_menu(x, t, mode, model=None):
    """Never drop a single option from a pooled menu. Either extend all or keep v115."""
    v, e = pairs(x, t)
    n, m = e.shape
    if mode == "always":
        return np.ones(n, dtype=bool)
    if mode == "tied":
        test = (np.abs(v[:, 0] - v[:, 1]) > TOL).any(1)
    elif mode == "guide":
        test = v[:, 1, 0] - v[:, 0, 0] >= FLOOR
    elif mode == "learned":
        z = features(v)
        w = np.asarray(model["w"], float)
        threshold = model["threshold"]
        if (
            w.shape != (z.shape[1],)
            or not np.isfinite(w).all()
            or not np.isfinite(threshold)
        ):
            raise ValueError("invalid screen weights")
        test = z @ w >= threshold
    else:
        raise ValueError("unknown screening policy")
    # Respect every terminal result. An ended branch can change how the
    # remaining scores are combined, even when its current value is tied.
    return e.any(1) | test.reshape(n, m - 1).any(1)


def calibrate(x, t, group, deep):
    from jepa_reversal import logistic

    v, terminal = pairs(x, t)
    if (
        terminal.shape != (len(x), 2)
        or deep.shape != (len(x),)
        or group.shape != (len(x),)
    ):
        raise ValueError("expected recorded action pairs")
    if not np.isfinite(deep).all() or (np.abs(deep) > 1).any():
        raise ValueError("invalid deep estimates")
    # Reserve one quarter of fitting matchups for the cutoff. The frozen
    # five-turn evaluator used all fitting groups, including this quarter.
    calibration = np.unique(group, return_inverse=True)[1].reshape(-1) % 4 == 0
    live = ~terminal.any(1)
    train = live & ~calibration
    positive = deep >= FLOOR
    cut = live & calibration & positive
    if cut.sum() < 20 or len(np.unique(positive[train])) < 2:
        raise ValueError("insufficient data for threshold")
    z = features(v)
    w = logistic(
        z[train],
        positive[train].astype(float),
        np.r_[0.1, np.full(z.shape[1] - 1, 3.0)],
    )
    values = z[cut] @ w
    threshold = np.sort(values)[len(values) // 20]
    return dict(
        w=w.tolist(),
        threshold=float(threshold),
        fit=int(train.sum()),
        calibration=int((live & calibration).sum()),
        positives=int(cut.sum()),
        kept=int((values >= threshold).sum()),
    )
