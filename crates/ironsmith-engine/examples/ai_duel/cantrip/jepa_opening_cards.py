"""Additive and pairwise card effects for a London keep decision."""

from collections import Counter
from itertools import combinations
import numpy as np
from scipy import sparse
from scipy.optimize import minimize
from scipy.special import expit
from jepa_frontier import check

SEED = 261233
PENALTY = 180.0
ARMS = ("name", "pair", "text", "permuted")
PAIR_SCALE = 1 / np.sqrt(6.0)


def counts(hand, pairs):
    vals = Counter((n,) for n in hand)
    if pairs:
        vals.update(combinations(sorted(hand), 2))
    return vals


def basis(lists):
    # The observed training decklists determine the vocabulary, never held hands.
    keys = set()
    for deck in lists:
        keys.update(counts(list(Counter(deck).elements()), True))
    return sorted(keys)


def deviation(info, deck, pairs=False):
    """Observed copies minus the expectation from a uniform seven, without replacement."""
    check(
        set(info) == {"actor", "hand", "redraw"}
        and info["actor"] in (0, 1)
        and type(info["redraw"]) is bool,
        "bad visible offer",
    )
    check(
        sum(deck.values()) == 60
        and all(type(n) is int and n > 0 for n in deck.values()),
        "bad list",
    )
    hand = info["hand"]
    check(len(hand) == 7 and Counter(hand) <= Counter(deck), "impossible offer")
    if info["redraw"]:
        return {}
    out = counts(hand, pairs)
    for card, n in deck.items():
        out[card,] -= n * 7 / 60
    if pairs:
        # There are 21 pairs in the offered hand and 1,770 in a 60-card deck.
        for c, n in deck.items():
            if n > 1:
                out[c, c] -= 21 * (n * (n - 1) // 2) / 1770
        for x, y in combinations(sorted(deck), 2):
            out[x, y] -= 21 * deck[x] * deck[y] / 1770
    return out


def matrix(offers, keys, pairs):
    ids = {k: j for j, k in enumerate(keys)}
    check(
        len(ids) == len(keys)
        and all(len(k) in ((1, 2) if pairs else (1,)) for k in keys),
        "bad basis",
    )
    idx = []
    data = []
    ptr = [0]
    for info, deck in offers:
        for k, z in deviation(info, deck, pairs).items():
            if k in ids and z != 0:
                idx.append(ids[k])
                data.append(z * (PAIR_SCALE if len(k) == 2 else 1))
        ptr.append(len(idx))
    return sparse.csr_matrix((data, idx, ptr), shape=(len(ptr) - 1, len(ids)))


def projection(table):
    check(table.ndim == 2 and np.isfinite(table).all(), "invalid card table")
    t = table.astype(float) - table.mean(0, dtype=float)
    n = np.linalg.norm(t, axis=1)
    check((n > 0).all(), "empty card vector")
    return t / n[:, None]


def duel_pairs(games):
    groups = {}
    seen = set()
    for i, (g, order, seed) in enumerate(
        zip(games["group"], games["order"], games["seed"], strict=True)
    ):
        check(seed not in seen, "duplicate deal")
        seen.add(seed)
        groups.setdefault((g, *order), []).append(i)
    y = games["winner"]
    check(len(y) == len(seen) and set(y.tolist()) == {0, 1}, "need decisive outcomes")
    a, b = zip(
        *[
            (a, b)
            for ids in groups.values()
            for a, b in combinations(ids, 2)
            if y[a] != y[b]
        ]
    )
    return np.array(a), np.array(b)


def contrast(x, l, r):
    return (x[2 * l] - x[2 * l + 1]) - (x[2 * r] - x[2 * r + 1])


def fit(x, offset, y):
    """Conditional logistic regression with a frozen prior logit, no intercept."""
    check(
        x.ndim == 2
        and len(y) > 0
        and (x.shape[0],) == offset.shape == y.shape
        and set(y.tolist()) <= {1, -1},
        "bad fit",
    )

    def loss(w):
        logits = offset + x @ w
        score = -y * logits
        return (
            np.logaddexp(0, score).sum() + 0.5 * PENALTY * (w @ w),
            x.T @ (-y * expit(score)) + PENALTY * w,
        )

    r = minimize(
        loss,
        np.zeros(x.shape[1]),
        jac=True,
        method="L-BFGS-B",
        options=dict(maxiter=200, gtol=1e-7, ftol=1e-14),
    )
    check(
        r.success and np.abs(r.jac).max() < 1e-4 and np.isfinite(r.x).all(),
        "unfinished correction",
    )
    return r.x


class Model:
    """The public text features are used only to tie card effects during fitting."""

    def __init__(self, names, table, training_lists):
        self.keys = basis(training_lists)
        self.single = [k for k in self.keys if len(k) == 1]
        self.names = [(n,) for n in names]
        check(
            set(self.single) <= set(self.names) and len(names) == len(table),
            "missing names",
        )
        self.text = projection(table)
        self.shuffled = self.text[np.random.default_rng(SEED).permutation(len(table))]

    def features(self, offers, arm):
        check(arm in ARMS, "bad arm")
        if arm == "pair":
            return matrix(offers, self.keys, True)
        if arm == "name":
            return matrix(offers, self.single, False)
        return matrix(offers, self.names, False) @ (
            self.text if arm == "text" else self.shuffled
        )

    def train(self, offers, games, prior):
        a, b = duel_pairs(games)
        y = games["winner"][a] - games["winner"][b]
        baseline = contrast(prior.reshape(-1), a, b)
        check(
            len(offers) == 2 * len(games["seed"]) and np.isfinite(baseline).all(),
            "bad training layout",
        )
        return {
            k: fit(contrast(self.features(offers, k), a, b), baseline, y) for k in ARMS
        }

    def predict(self, offers, prior, heads):
        check(
            prior.shape == (len(offers),) and set(heads) == set(ARMS), "bad predictions"
        )
        result = {"roles": prior.copy()}
        for arm, w in heads.items():
            result[arm] = prior + self.features(offers, arm) @ w
            check(np.isfinite(result[arm]).all(), "prediction error")
        return result
