"""Distill paired rollout advantages into a pre-search head on frozen card forecasts."""

import numpy as np
from jepa_frontier import check
from jepa_swing import features

MODELS = ("medium", "jepa", "control")
TARGETS = ("terminal", "paired", "placebo")
PENALTIES = (1000.0, 100.0, 10.0, 1.0, 0.1)
FOLDS = 5


def training_targets(y, paths, end):
    """Future turns are labels only. The terminal target is alternative minus v115."""
    y = np.asarray(y, float)
    values = np.asarray(paths, float)
    check(
        y.shape == (len(y), 2)
        and len(y) > 0
        and np.isin(y, [0, 1]).all()
        and values.shape == (len(y), 2, 9, 3)
        and end.shape == values.shape[:-1]
        and end.dtype == bool
        and np.isfinite(values).all()
        and (values >= 0).all()
        and (values <= 1).all(),
        "bad paired trajectories",
    )
    check(
        not (end[:, :, :-1] & ~end[:, :, 1:]).any()
        and not (end[..., None] & (values != y[:, :, None, None])).any(),
        "inconsistent terminal padding",
    )
    terminal = y[:, 1] - y[:, 0]
    # Blend the first five turn-boundary estimates from both seats and the joint value.
    dense = (values[:, 1, :5] - values[:, 0, :5]).mean(axis=(1, 2))
    permuted = np.random.default_rng(14012).permutation(dense)
    return np.column_stack(
        (terminal, (terminal + dense) / 2, (terminal + permuted) / 2)
    )


def encode(delta, q):
    """No game labels, seat metadata, hidden cards or observations after the fork."""
    action = features(delta, q, "action")
    future = features(delta, q, "future")
    return np.hstack((action, future)) / np.sqrt(2)


def ridge(x, targets, penalty):
    """Share the matrix factorization between targets. Intercepts stay unpenalized."""
    check(
        x.ndim == targets.ndim == 2
        and len(x) == len(targets) > 0
        and np.isfinite(x).all()
        and np.isfinite(targets).all()
        and penalty > 0,
        "invalid regression input",
    )
    center = x.mean(0)
    delta = x - center
    weights = np.linalg.solve(
        delta.T @ delta + np.eye(x.shape[1]) * penalty,
        delta.T @ (targets - targets.mean(0)),
    )
    return np.vstack((targets.mean(0) - center @ weights, weights))


def predict(x, weights):
    check(
        x.ndim == weights.ndim == 2
        and x.shape[1] + 1 == len(weights)
        and np.isfinite(weights).all()
        and np.isfinite(x).all(),
        "invalid head",
    )
    return np.clip(weights[0] + x @ weights[1:], -1.0, 1.0)


def fit(x, targets, groups):
    check(
        targets.shape == (len(x), len(TARGETS))
        and groups.shape == (len(x),)
        and np.isin(targets[:, 0], [-1, 0, 1]).all(),
        "invalid fold inputs",
    )
    ids, index = np.unique(groups, return_inverse=True)
    check(len(ids) >= FOLDS, "missing outer groups")
    folds = index.reshape(-1) % FOLDS
    errors, heads = [], []
    for penalty in PENALTIES:
        oof = np.empty_like(targets, dtype=float)
        for fold in range(FOLDS):
            take = folds == fold
            w = ridge(x[~take], targets[~take], penalty)
            oof[take] = predict(x[take], w)
        # Compare every head on actual outcome changes, including all exact ties.
        errors.append(((oof - targets[:, 0:1]) ** 2).mean(0))
        heads.append(ridge(x, targets, penalty))
    best = np.argmin(errors, axis=0)
    weights = np.column_stack([heads[k][:, j] for j, k in enumerate(best)])
    return weights, dict(
        cv_mse=np.asarray(errors).tolist(), penalties=[PENALTIES[k] for k in best]
    )


def comparison(panel, pred, ref):
    """Paired MSE difference over all roots, sampling unordered matchups."""
    y = panel.y
    check(
        pred.shape == ref.shape == y.shape
        and np.isfinite(pred).all()
        and np.isfinite(ref).all(),
        "invalid comparison",
    )
    diff = (pred - y) ** 2 - (ref - y) ** 2
    sums = np.bincount(panel.idx, weights=diff)
    counts = np.bincount(panel.idx)
    boot = sums[panel.draws].sum(1) / counts[panel.draws].sum(1)
    return dict(
        delta=float(diff.mean()), interval95=np.quantile(boot, [0.025, 0.975]).tolist()
    )


def ballot(allowed, five, stop, values):
    check(
        allowed.shape == five.shape == stop.shape == values.shape
        and allowed.dtype == five.dtype == stop.dtype == bool
        and np.isfinite(values).all()
        and not ((five | stop) & ~allowed).any(),
        "ineligible search votes",
    )
    return {
        "direct": allowed & (values > 0.032),
        "resolve": (five & stop) | ((five ^ stop) & (values > 0)),
    }
