"""Weigh sampled turn boundaries by agreement between evaluators and across time."""

import numpy as np

# A value from each point of view and the joint evaluator of both seats.
HEADS = 3
PENALTIES = (0.001, 0.0001, 0.00001)


def inputs(x, done, depth):
    """Check a prefix in isolation. Never read a later score to pick an earlier action."""
    v = np.array(x[:, :, :depth], dtype=float)
    terminal = done[:, :, :depth]
    if (
        v.ndim != 4
        or v.shape[1] < 2
        or v.shape[2:] != (depth, HEADS)
        or depth < 1
        or not len(v)
        or not np.isfinite(v).all()
        or (v < 0).any()
        or (v > 1).any()
        or terminal.shape != v.shape[:3]
        or terminal.dtype != np.bool_
    ):
        raise ValueError("invalid sampled path")
    t = v[terminal]
    if (
        not np.isin(t, [0.0, 0.5, 1.0]).all()
        or not np.array_equal(t, np.repeat(t[:, :1], HEADS, axis=1))
        or np.any(terminal[:, :, :-1] & ~terminal[:, :, 1:])
        or np.any((v[:, :, :-1] != v[:, :, 1:]) & terminal[:, :, :-1, None])
    ):
        raise ValueError("terminal branch changed")
    return v, terminal


def prepare(v, terminal, adaptive):
    # Pool each sample with a single set of weights across ALL moves. This
    # preserves ties, keeps values convex, and makes candidate order irrelevant.
    centered = v - v.mean(1, keepdims=True)
    gap = np.ptp(v, axis=1)
    ready = terminal[:, :, -1].any(1)
    valid = np.ones_like(gap, dtype=bool)
    valid[ready, :-1] = False
    if not adaptive:
        return valid, None
    peers = centered.mean(3, keepdims=True)
    history = centered.mean(2, keepdims=True)

    def spread(x):
        return np.log1p(np.abs(x).mean(1) / 0.04)

    def conflict(a, b):
        return np.tanh(a / 0.04) * np.tanh(b / 0.04)

    # Differences and sign agreement are symmetric in the arms. A shared
    # shift to every action provides no evidence that a move changed the game.
    context = np.stack(
        [
            np.log1p(gap / 0.08),
            spread(centered - peers),
            spread(centered - history),
            conflict(centered, peers).mean(1),
            conflict(centered, history).mean(1),
            spread(v - v.mean(3, keepdims=True)),
            np.abs(2 * v.mean(1) - 1),
        ],
        axis=-1,
    )
    return valid, context


def init(depth, adaptive):
    # Weak uniform prior over the steps and the three perspectives.
    return np.zeros((depth + (7 if adaptive else 0), HEADS), dtype=float)


def pooling(w, features):
    mask, z = features
    h = mask.shape[1]
    if w.shape != init(h, z is not None).shape or not np.isfinite(w).all():
        raise ValueError("wrong pool weights")
    scores = np.broadcast_to(w[:h], mask.shape)
    if z is not None:
        scores = scores + np.einsum("bthd,dh->bth", z, w[h:])
    scores = np.where(mask, scores, -np.inf)
    a = np.exp(scores - scores.max((1, 2), keepdims=True))
    return a / a.sum((1, 2), keepdims=True)


def objective(w, features, delta, y, penalty):
    """Fit on differences alone. Each paired intervention contributes once."""
    a = pooling(w, features)
    d = (delta * a).sum((1, 2))
    err = d - y
    loss = np.mean(err**2) + penalty * np.sum(w**2)
    g = 2 * err[:, None, None] / len(d) * a * (delta - d[:, None, None])
    grad = g.sum(0)
    z = features[1]
    if z is not None:
        grad = np.vstack((grad, np.einsum("bth,bthd->dh", g, z)))
    return loss, grad + 2 * penalty * w


def fit(x, done, y, group, depth, adaptive):
    from scipy.optimize import minimize

    v, t = inputs(x, done, depth)
    if (
        v.shape[1] != 2
        or y.shape != (len(v),)
        or not np.isin(y, [-1, -0.5, 0, 0.5, 1]).all()
        or group.shape != (len(v),)
        or len(np.unique(group)) < 4
    ):
        raise ValueError("need paired moves from at least four training matchups")
    v0 = init(depth, adaptive)
    delta = v[:, 1] - v[:, 0]
    features = prepare(v, t, adaptive)
    folds = np.unique(group, return_inverse=True)[1].reshape(-1) % 4

    def train(ids, penalty):
        subset = tuple(z[ids] if z is not None else None for z in features)
        diff, target = delta[ids], y[ids]

        def evaluate(flat):
            loss, g = objective(flat.reshape(v0.shape), subset, diff, target, penalty)
            return loss, g.ravel()

        ans = minimize(
            evaluate,
            v0.ravel(),
            method="L-BFGS-B",
            jac=True,
            options=dict(maxiter=250, gtol=1e-8, ftol=1e-12),
        )
        if not ans.success:
            raise ValueError(ans.message)
        return ans.x.reshape(v0.shape)

    scores = np.zeros((len(v), len(PENALTIES)))
    for fold in range(4):
        held = folds == fold
        target = tuple(z[held] if z is not None else None for z in features)
        for j, p in enumerate(PENALTIES):
            w = train(~held, p)
            scores[held, j] = (pooling(w, target) * delta[held]).sum((1, 2))
    losses = ((scores - y[:, None]) ** 2).mean(0)
    penalty = PENALTIES[int(losses.argmin())]
    weights = train(np.ones(len(y), dtype=bool), penalty)
    return dict(
        depth=depth,
        adaptive=adaptive,
        weights=weights.tolist(),
        penalty=penalty,
        cv_mse=losses.tolist(),
    )


def score(x, done, model):
    v, t = inputs(x, done, model["depth"])
    weights = pooling(np.array(model["weights"]), prepare(v, t, model["adaptive"]))
    out = (v * weights[:, None]).sum((2, 3))
    # Return exact results for terminal moves, avoiding floating point drift.
    return np.where(t[:, :, -1], v[:, :, -1, 0], out).clip(0, 1)


def control(x, done, depth, kind):
    v, t = inputs(x, done, depth)
    last = v[:, :, -1, 0]
    if kind == "last":
        return last
    if kind == "two":
        mix = (v[:, :, 0, 0] + last) * 0.5
    elif kind == "guide":
        mix = v[:, :, :, 0].mean(2)
    elif kind == "opposed":
        mix = v[:, :, :, 2].mean(2)
        last = v[:, :, -1, 2]
    elif kind == "uniform":
        return score(
            x, done, dict(depth=depth, adaptive=False, weights=init(depth, False))
        )
    else:
        raise ValueError("unknown pooling method")
    return np.where(t[:, :, -1].any(1, keepdims=True), last, mix)
