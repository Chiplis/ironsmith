"""Rank current recommendations by comparing matched, divergent continuations."""

from itertools import combinations
import math
import numpy as np
from jepa_frontier import check

EXPERTS = tuple(
    [
        "resources-segments",
        "outlook",
        "follow-segments",
        "segmented",
        "initiative",
        "route",
        "counterplay",
        "develop",
        "distribution",
        "distribution-full",
        "hand-dev",
        "impact-control",
        "impact-dev",
        "impact-leaf",
        "interrupt",
        "medium-base",
        "medium-bulk-dev",
        "scale-control-dev",
        "sequence",
        "settle",
        "strategy",
        "supported",
        "table",
        "table-control",
        "temporal-dev",
        "temporal-far-dev",
        "tournament",
        "trajectory",
        "windows-dev",
    ]
)
BASE = EXPERTS[0]
CATEGORIES = (
    "Pass",
    "PlayLand",
    "CastSpell",
    "ActivateAbility",
    "Pick",
    "Attack",
    "Stay",
    "Block",
    "NoBlock",
    "Yes",
    "No",
)
PENALTY = 4.0
CUTOFF = math.log(1.5)
RULES = ("guarded", "ranking", "support", "experts", "plurality")


def streams(d):
    """Strip all outcomes and any follow-up search from the per-prompt views."""
    by_id = {p["index"]: p for p in d["probes"]}
    check(len(by_id) == len(d["probes"]), "ambiguous probe")
    changes = {}
    for r in d["changes"]:
        i = r["index"]
        check(
            0 <= i < d["prompts"]
            and i > max(changes, default=-1)
            and r["base"] != r["choice"],
            "bad override",
        )
        p = by_id[i]
        check(
            all(r[k] == p[k] for k in ("observation", "turn", "ask"))
            and r["choice"] == p["chosen"]
            and r["base"] == p["choices"][0]
            and len(set(p["choices"])) == len(p["choices"]) == len(p["names"]),
            "wrong action",
        )
        j = p["choices"].index(r["choice"])
        paired = []
        for t in p["trials"]:
            if "values" in t:
                v = t["values"]
                check(
                    len(v) == len(p["choices"])
                    and all(math.isfinite(x) and 0 <= x <= 1 for x in v),
                    "bad evidence",
                )
                paired.append((float(v[0]), float(v[j])))
        names = tuple(p["names"][k].split()[0] for k in [0, j])
        changes[i] = dict(
            turn=r["turn"],
            observation=r["observation"],
            base=r["base"],
            ask=r["ask"],
            choice=r["choice"],
            names=names,
            paired=paired,
        )
    return changes


def stats(p):
    if not p["paired"]:
        return np.zeros(9)
    a, b = np.array(p["paired"]).T
    diff = b - a
    return np.array(
        [
            1.0,
            len(diff) >= 2,
            a.mean() - 0.5,
            np.ptp(a),
            np.tanh(5 * diff.mean()),
            np.tanh(5 * diff.min()),
            np.tanh(5 * diff.max()),
            float((diff > 0).mean()),
            float((b == 1).mean()),
        ]
    )


def current(active, changes):
    """The only information supplied at decision time is this prompt's ballot."""
    check(
        active
        and len(set(active)) == len(active)
        and set(active) <= set(EXPERTS)
        and changes
        and set(changes) <= set(active),
        "missing voters",
    )
    ref = next(iter(changes.values()))
    base = ref["base"]
    check(
        all(
            all(p[f] == ref[f] for f in ("base", "turn", "ask", "observation"))
            and p["choice"] != base
            and p["names"][0] == ref["names"][0]
            and set(p)
            == {"turn", "observation", "base", "ask", "choice", "names", "paired"}
            for p in changes.values()
        ),
        "inconsistent prompt or hidden field",
    )
    options = {}
    for k in active:
        move = changes[k]["choice"] if k in changes else base
        options.setdefault(move, []).append(k)
    ballots = []
    for j, (move, support) in enumerate(options.items()):
        flags = np.array([k in support for k in EXPERTS], float)
        count = len(support)
        membership = np.r_[
            flags / np.sqrt(count),
            float(j == 0),
            count / len(active),
            math.log(count) / math.log(len(EXPERTS)),
        ]
        if move == base:
            info = np.zeros(1 + 2 * len(CATEGORIES) + 3 + 18)
        else:
            values = [changes[k] for k in support]
            old, new = values[0]["names"]
            check(
                all(p["names"] == (old, new) for p in values), "different move families"
            )
            kinds = [x == c for x in [old, new] for c in CATEGORIES]
            t = ref["turn"]
            trial = np.stack([stats(p) for p in values])
            info = np.r_[
                1.0, kinds, t <= 3, 4 <= t <= 9, t >= 10, trial.mean(0), trial[0]
            ]
        ballots.append(
            dict(choice=move, support=tuple(support), vector=np.r_[membership, info])
        )
    return ballots


def branches(rows):
    """Return all possible disagreement nodes without terminal scores."""
    check(tuple(rows) == EXPERTS, "different expert panel")
    result = {}

    def expand(active, start):
        for i in sorted(set().union(*(rows[k].keys() for k in active))):
            if i < start:
                continue
            at = {k: rows[k][i] for k in active if i in rows[k]}
            ref = next(iter(at.values()))
            ballot = current(active, at)
            if len(ballot) < 2:
                continue
            result[active] = dict(
                index=i,
                base=ref["base"],
                turn=ref["turn"],
                observation=ref["observation"],
                ballot=ballot,
            )
            for v in ballot:
                if len(v["support"]) > 1:
                    expand(v["support"], i + 1)
            break

    expand(EXPERTS, 0)
    return result


def lessons(tree, wins):
    """Soft pairwise counts reflect differences in complete game results.

    Each child corresponds to one available choice and a uniform mixture of its
    supporting continuations. A tie between two completed games carries no
    directional signal. Give every fork equal total mass before removing ties.
    """
    check(
        set(wins) == set(EXPERTS) and all(x in (0, 1) for x in wins.values()),
        "bad continuation",
    )
    for v in tree.values():
        items = v["ballot"]
        weight = 1 / math.comb(len(items), 2)
        for left, right in combinations(items, 2):
            a, b = [
                sum(wins[k] for k in item["support"]) / len(item["support"])
                for item in (left, right)
            ]
            pos, neg = weight * a * (1 - b), weight * b * (1 - a)
            if pos + neg > 0:
                yield left["vector"] - right["vector"], pos, neg


def ranker(X, pos, neg):
    """Penalized Bradley-Terry fit with a shared score for alternatives at each fork."""
    check(
        X.ndim == 2
        and pos.shape == neg.shape == (len(X),)
        and (pos >= 0).all()
        and (neg >= 0).all()
        and np.isfinite(X).all()
        and np.isfinite(pos + neg).all()
        and (pos + neg).sum() > 0,
        "bad training contrasts",
    )
    w = np.zeros(X.shape[1])
    for _ in range(50):
        prob = 1 / (1 + np.exp(-(X @ w).clip(-50, 50)))
        grad = X.T @ ((pos + neg) * prob - pos) + PENALTY * w
        if np.abs(grad).max() < 1e-8:
            return w
        h = (X.T * ((pos + neg) * prob * (1 - prob))) @ X + PENALTY * np.eye(len(w))
        w -= np.linalg.solve(h, grad)
    raise ValueError("rank fit did not converge")


def fit(samples):
    x, positive, negative = map(np.asarray, zip(*samples))
    full = ranker(x, positive, negative)
    k = len(EXPERTS) + 3
    return {
        "ranking": full,
        "experts": np.r_[ranker(x[:, :k], positive, negative), np.zeros(len(full) - k)],
    }


def pick(ballot, heads, rule):
    check(rule in RULES and len(ballot) >= 2, "missing choice")
    if rule == "plurality":
        scores = [float(len(t["support"])) for t in ballot]
    else:
        w = heads["experts" if rule == "experts" else "ranking"]
        scores = [float(w @ t["vector"]) for t in ballot]
    check(np.isfinite(scores).all(), "invalid ranking")
    j = int(np.argmax(scores))
    if rule in ("guarded", "support") and scores[j] - scores[0] < CUTOFF:
        j = 0
    if rule == "support" and len(ballot[j]["support"]) < 2:
        j = 0
    return j, scores


def choose(tree, heads, rule):
    """Compute the policy along one branch. Discard dissenters permanently."""
    active = EXPERTS
    events = []
    while active in tree:
        q = tree[active]
        j, scores = pick(q["ballot"], heads, rule)
        chosen = q["ballot"][j]
        events.append(
            dict(
                index=q["index"],
                observation=q["observation"],
                chosen=chosen["choice"],
                options=[b["choice"] for b in q["ballot"]],
                votes=[list(b["support"]) for b in q["ballot"]],
                scores=scores,
            )
        )
        new = chosen["support"]
        check(set(new) < set(active), "unsupported action")
        active = new
    return dict(witness=active[0], survivors=list(active), events=events)
