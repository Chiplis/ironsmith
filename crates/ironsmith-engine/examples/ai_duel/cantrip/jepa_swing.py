"""Estimate whether an intervention helps conditional on its changing the winner."""

import numpy as np
from jepa_frontier import check

PENALTIES = (10.0, 1.0, 0.1)
FOLDS = 5


def features(delta, q, kind):
    """Only signed changes from the same visible menu. No downstream observations."""
    delta = np.asarray(delta, float)
    q = np.asarray(q, float)
    check(
        delta.ndim == 3
        and delta.shape[1] == 3
        and len(delta) > 0
        and q.shape == (len(delta), 2)
        and np.isfinite(delta).all()
        and np.isfinite(q).all(),
        "invalid forecast",
    )
    if kind == "score":
        return np.tanh(20 * q) / np.sqrt(2)
    check(kind in ("action", "future"), "unknown representation")
    values = delta[:, :1] if kind == "action" else delta[:, 1:]
    length = np.linalg.norm(values, axis=2, keepdims=True)
    unit = values / np.maximum(length, 1e-6)
    return unit.reshape(len(delta), -1) / np.sqrt(values.shape[1])


def loss(logit, y):
    return np.logaddexp(0.0, -y * logit)


def fit(z, y, penalty):
    """L2 logistic regression with a free intercept. Validate convergence directly."""
    z = np.asarray(z, float)
    y = np.asarray(y, float)
    check(
        z.ndim == 2
        and y.shape == (len(z),)
        and set(y) == {-1, 1}
        and np.isfinite(z).all()
        and penalty > 0,
        "expected both directions",
    )
    x = np.c_[np.ones(len(z)), z]
    reg = np.full(x.shape[1], float(penalty))
    reg[0] = 0
    b = np.zeros(x.shape[1])

    def objective(w):
        return loss(x @ w, y).sum() + 0.5 * (reg * w) @ w

    for _ in range(60):
        p = 1 / (1 + np.exp(-(x @ b).clip(-60, 60)))
        grad = x.T @ (p - (y > 0)) + reg * b
        if np.linalg.norm(grad, np.inf) < 1.0e-6:
            return b
        h = x.T @ ((p * (1 - p))[:, None] * x) + np.diag(reg)
        step = np.linalg.solve(h, grad)
        start = objective(b)
        for scale in 2.0 ** (-np.arange(24)):
            new = b - scale * step
            if objective(new) <= start + 1e-12:
                b = new
                break
        else:
            raise ValueError("unresolved fit")
    raise ValueError("fit did not converge")


def predict(z, b):
    b = np.asarray(b, float)
    check(
        z.ndim == 2 and b.shape == (z.shape[1] + 1,) and np.isfinite(b).all(),
        "invalid head",
    )
    return z @ b[1:] + b[0]


def train(x, y, groups):
    check(
        x.ndim == 2
        and np.isin(y, [-1, 0, 1]).all()
        and len(groups) == len(y) == len(x),
        "bad training fold",
    )
    take = y != 0
    x, y, g = x[take], y[take], groups[take]
    index = np.unique(g, return_inverse=True)[1].reshape(-1) % FOLDS
    scores = []
    for penalty in PENALTIES:
        pred = np.zeros(len(y))
        for i in range(FOLDS):
            val = index == i
            check(val.any() and not set(g[val]) & set(g[~val]), "group split")
            b = fit(x[~val], y[~val], penalty)
            pred[val] = predict(x[val], b)
        scores.append(float(loss(pred, y).mean()))
    penalty = PENALTIES[np.argmin(scores)]
    return dict(penalty=penalty, cv=scores, weights=fit(x, y, penalty).tolist())


def select(fixed, adaptive, logits, rule):
    check(
        fixed.shape == adaptive.shape == logits.shape
        and np.isfinite(logits).all()
        and fixed.dtype == adaptive.dtype == np.bool_,
        "invalid proposals",
    )
    either = fixed | adaptive
    if rule == "direct":
        return logits > 0
    if rule == "veto":
        return either & (logits > 0)
    check(rule == "resolve", "unknown decision rule")
    return (fixed & adaptive) | (either & (logits > 0))


class Panel:
    """Bootstrap whole unordered matchups, retaining zero effects."""

    def __init__(self, y, group, deal):
        check(
            y.ndim == 1
            and y.shape == group.shape == deal.shape
            and np.isin(y, [-1, 0, 1]).all(),
            "wrong panel",
        )
        self.y = y
        self.deal = deal
        self.take = y != 0
        ids, self.idx = np.unique(group, return_inverse=True)
        self.idx = self.idx.flatten()
        self.groups = len(ids)
        self.draws = np.random.default_rng(84124).integers(
            len(ids), size=(12000, len(ids))
        )

    def diff(self, delta, mean=False):
        check(
            delta.shape == self.y.shape and not np.any(delta[~self.take]),
            "nonzero credit on unchanged result",
        )
        effect = np.bincount(self.idx, weights=delta, minlength=self.groups)
        sample = effect[self.draws].sum(1)
        value = effect.sum()
        if mean:
            denom = np.bincount(self.idx, weights=self.take, minlength=self.groups)[
                self.draws
            ].sum(1)
            check((denom > 0).all(), "empty sample")
            value /= self.take.sum()
            sample /= denom
        return dict(
            delta=float(value), interval95=np.quantile(sample, [0.025, 0.975]).tolist()
        )

    def vote(self, mask, ref):
        a = mask & (self.y > 0)
        b = mask & (self.y < 0)
        return dict(
            rescues=int(a.sum()),
            harms=int(b.sum()),
            net=int(self.y[mask].sum()),
            rescued_deals=len(np.unique(self.deal[a])),
            harmed_deals=len(np.unique(self.deal[b])),
            vs_five=self.diff(self.y * (mask.astype(int) - ref)),
        )

    def metrics(self, p):
        logit = p[self.take]
        y = self.y[self.take]
        return dict(
            log_loss=float(loss(logit, y).mean()),
            correct=int(((logit > 0) == (y > 0)).sum()),
            brier=float(np.mean((1 / (1 + np.exp(-logit)) - (y > 0)) ** 2)),
        )

    def compare(self, p, q):
        delta = np.zeros(len(p))
        m = self.take
        delta[m] = loss(p[m], self.y[m]) - loss(q[m], self.y[m])
        return self.diff(delta, mean=True)
