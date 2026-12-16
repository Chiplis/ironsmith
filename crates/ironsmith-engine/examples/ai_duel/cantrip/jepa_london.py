"""Estimate the benefit of a first seven over a fresh London redraw from the same deck."""

from collections import Counter
from functools import lru_cache
from itertools import combinations
import re
import numpy as np
from jepa_curve import mana, land, cost, affordable
from jepa_frontier import check

ARMS = ("keep", "curve", "roles", "match")
CUTOFF = -0.15
PENALTIES = (100.0, 30.0, 10.0, 3.0, 1.0)


@lru_cache(maxsize=4096)
def shape(text):
    t = text.lower()
    ty = next((l for l in t.splitlines() if l.startswith("type:")), "")
    symbols = cost(text)
    mv = sum(int(k) if k.isdigit() else int(k != "X") for k in symbols)
    body = "creature" in ty
    free = "rather than pay" in t or "without paying" in t
    remove = bool(
        re.search(
            r"(?:destroy|exile|return) (?:up to .+? )?target (?:non\w+ )?(?:creature|permanent)|deals? \d damage",
            t,
        )
    )
    draw = bool(
        re.search(
            r"draw (a|two|three|x) cards?|look at the top|scry [1-9]|surveil [1-9]", t
        )
    )
    mana_card = land(text) or ("add " in t and "{t}" in t)
    rock = bool(symbols == ("0",) and mana_card)
    return np.asarray(
        [
            land(text),
            body,
            body and mv <= 2,
            "haste" in t,
            not land(text) and mv <= 1,
            not land(text) and mv >= 4,
            remove,
            draw,
            "counter target" in t and "spell" in t,
            "discard" in t and ("opponent" in t or "target player" in t),
            "graveyard" in t,
            "artifact" in ty,
            "search your library" in t,
            free,
            mana_card and not land(text),
            rock,
            "enters tapped" in t and land(text),
            "cycling" in t,
            "flying" in t,
            "instant" in ty,
        ],
        float,
    )


class Opening:
    """An input is one player's sorted seven, seat, original lists and v115 proposal."""

    def __init__(self, texts):
        self.texts = texts
        self.decks = {}

    def pool(self, counts):
        key = tuple(sorted(counts.items()))
        if key not in self.decks:
            check(
                sum(counts.values()) == 60
                and all(type(n) == int and n >= 1 for n in counts.values()),
                "need complete public deck",
            )
            self.decks[key] = sum(shape(self.texts[k]) * n for k, n in key) / 60.0
        return self.decks[key]

    def encode(self, info, own, enemy):
        check(
            set(info) == {"hand", "redraw", "actor"}
            and info["actor"] in (0, 1)
            and type(info["redraw"]) == bool
            and len(info["hand"]) == 7
            and Counter(info["hand"]) <= Counter(own),
            "invalid opening view",
        )
        hand = sorted(info["hand"])
        me, foe = self.pool(own), self.pool(enemy)
        texts = [self.texts[k] for k in hand]
        summary = np.stack([shape(t) for t in texts])
        supply = [mana(t) for t in texts if land(t)]
        fast = [mana(t) for t, s in zip(texts, summary) if s[15]]
        spells = [i for i, s in enumerate(summary) if not (s[0] or s[15])]
        n = len(supply)

        def usable(turn):
            src = [list(v) + fast for v in combinations(supply, min(n, turn))]
            return [
                i
                for i in spells
                if cost(texts[i]) and any(affordable(cost(texts[i]), v) for v in src)
            ]

        early = usable(1)
        second = usable(2)
        third = usable(3)
        energy = summary[second].sum(axis=0)
        freq = summary.sum(axis=0)
        curve = np.asarray(
            [
                n <= 1,
                n == 2,
                n == 3,
                n >= 4,
                n >= 5,
                len(fast),
                len(early) / 2,
                len(second) / 3,
                len(third) / 3,
                len(early) == 0,
                len(second) == 0,
                len(third) == 0,
                len(spells) - len(third),
                len(set.union(set(), *supply)) / 4,
                len(hand) - len(set(hand)),
                info["actor"] == 0,
            ],
            float,
        )
        # Center the hand roles by the printed composition of that player's full list.
        roles = np.r_[(freq - me * 7) / 2, energy[[1, 2, 6, 7, 8, 14, 19]] / 2]
        interactions = np.array(
            [
                freq[6] * foe[1],
                freq[8] * (1 - foe[1] - foe[0]),
                freq[9] * (foe[7] + foe[8]),
                energy[2] * (foe[2] + foe[6]),
                freq[1] * foe[6],
                freq[1] * foe[8],
                freq[4] * foe[4],
                freq[4] * me[4],
                freq[10] * me[10],
                freq[11] * me[11],
                freq[7] * (1 - foe[2]),
                freq[12] * me[0],
                (n - 3) * me[5],
                freq[17] * (n <= 1),
                freq[5] * len(fast),
                energy[6] * foe[2],
                (len(early) == 0) * foe[2],
                float(info["actor"]) * (freq[4] - 7 * me[4]) / 2,
            ]
        )
        parts = [np.ones(1), curve, roles, interactions]
        # v115 decides all subsequent redraws. Ignore the specific discarded cards.
        return {
            k: np.concatenate(parts[: j + 1]) * float(not info["redraw"])
            for j, k in enumerate(ARMS)
        }

    def decide(self, info, own, enemy, model):
        values = self.encode(info, own, enemy)[model["arm"]]
        weights = np.asarray(model["weights"], float)
        check(
            weights.shape == values.shape and np.isfinite(weights).all(), "bad weights"
        )
        advantage = float(values @ weights)
        return dict(advantage=advantage, redraw=info["redraw"] or advantage < CUTOFF)


def fit(x, y, penalty):
    """No intercept. Flipping which seed won negates the conditional log odds."""
    check(
        len(x) == len(y)
        and x.ndim == 2
        and y.shape == (len(x),)
        and set(np.unique(y)) <= {-1.0, 1.0}
        and len(y) > 0
        and penalty > 0
        and np.isfinite(x).all(),
        "invalid paired data",
    )
    from sklearn.linear_model import LogisticRegression

    # Mirror each contrast and split its weight across both orientations.
    m = LogisticRegression(
        C=0.5 / penalty, solver="lbfgs", fit_intercept=False, max_iter=500, tol=1e-10
    )
    m.fit(np.vstack([x, -x]), np.r_[y, -y])
    w = m.coef_.ravel()
    grad = penalty * w - x.T @ (y / (1 + np.exp((y * (x @ w)).clip(-60, 60))))
    check(np.abs(grad).max() < 1e-3 and m.n_iter_[0] < 500, "unfinished fit")
    return w


def train(x, y, pairs, arm):
    check(arm in ARMS and len(pairs) == len(y), "bad pair groups")
    idx = np.unique(pairs, return_inverse=True)[1].reshape(-1) % 5
    losses = []
    for penalty in PENALTIES:
        p = np.zeros(len(y))
        for fold in range(5):
            test = idx == fold
            check(np.any(test) and not set(pairs[test]) & set(pairs[~test]), "leakage")
            p[test] = x[test] @ fit(x[~test], y[~test], penalty)
        losses.append(float(np.logaddexp(0.0, -p * y).mean()))
    best = PENALTIES[np.argmin(losses)]
    return dict(arm=arm, cv=losses, penalty=best, weights=fit(x, y, best).tolist())
