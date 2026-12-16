"""A regularized interaction between the current move and an earlier move on this turn."""

import numpy as np
from jepa_frontier import check
from jepa_swing import FOLDS, PENALTIES, fit, loss

RULES = ("current", "kind", "memory")


def features(deltas):
    """Normalize horizons independently, exactly as for the previous frozen probe."""
    x = np.asarray(deltas, float)
    check(x.ndim == 3 and x.shape[1] == 2 and np.isfinite(x).all(), "invalid futures")
    x = x / np.maximum(1e-6, np.linalg.norm(x, axis=2, keepdims=True))
    return x.reshape(len(x), -1) / np.sqrt(2)


def inputs(current, prior, kind):
    x, h = features(current), features(prior)
    k = np.asarray(kind)
    check(
        x.shape == h.shape
        and k.shape == (len(x),)
        and np.isin(k, [0, 1, 2, 3]).all()
        and not h[k == 0].any(),
        "wrong previous contribution",
    )
    return x, h, k


def gram(q, r, rule):
    """Linear features plus their outer product, without materializing a 65k vector."""
    x, h, k = q
    u, v, t = r
    check(rule in RULES, "unknown head")
    result = x @ u.T
    if rule == "kind":
        result *= 1 + ((k[:, None] == t[None, :]) & (k[:, None] != 0))
    if rule == "memory":
        result *= 1 + h @ v.T
    return result


def factor(k):
    check(
        k.ndim == 2
        and k.shape[0] == k.shape[1]
        and np.isfinite(k).all()
        and np.allclose(k, k.T, atol=1e-9),
        "invalid kernel",
    )
    s, basis = np.linalg.eigh(k)
    check(s.min() > -1e-7, "indefinite kernel")
    keep = s > 1e-10
    return basis[:, keep], np.sqrt(s[keep])


def estimate(train, labels, query, penalty):
    u, scale = factor(train)
    # Every coefficient lives in the span of fitting rows. The free
    # intercept survives even when all input differences vanish.
    theta = fit(u * scale, labels, penalty)
    alpha = u @ (theta[1:] / scale)
    check(np.isfinite(alpha).all() and np.isfinite(theta[0]), "nonfinite fit")
    return query @ alpha + theta[0], dict(alpha=alpha.tolist(), bias=float(theta[0]))


def fit_head(bank, y, groups, rule):
    y = np.asarray(y)
    groups = np.asarray(groups)
    check(
        y.shape == groups.shape == (len(bank[0]),) and set(y) == {-1, 1},
        "expected direction labels",
    )
    k = gram(bank, bank, rule)
    fold = np.unique(groups, return_inverse=True)[1].flatten() % FOLDS
    pred = np.empty((len(PENALTIES), len(y)))
    for j in range(FOLDS):
        held = fold == j
        check(held.any() and not set(groups[held]) & set(groups[~held]), "leaky fold")
        train = k[~held][:, ~held]
        query = k[held][:, ~held]
        for i, p in enumerate(PENALTIES):
            pred[i, held] = estimate(train, y[~held], query, p)[0]
    cv = loss(pred, y[None, :]).mean(1)
    p = PENALTIES[cv.argmin()]
    return dict(rule=rule, penalty=p, cv=cv.tolist(), **estimate(k, y, k, p)[1])


def score(query, bank, model):
    check(model["rule"] in RULES and len(model["alpha"]) == len(bank[0]), "wrong basis")
    v = gram(query, bank, model["rule"]) @ np.asarray(model["alpha"]) + model["bias"]
    check(np.isfinite(v).all(), "invalid logits")
    return v
