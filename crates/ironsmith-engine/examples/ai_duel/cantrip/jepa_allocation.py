"""Rank the expected return from simulating a visible option beyond turn one."""

import numpy as np
from jepa_triage import design, calibrate
from jepa_path_screen import TOL, pairs
from jepa_extension import MARGIN
from jepa_frontier import check
from jepa_recurrence import priority
from jepa_distance import public

ARMS = ("context", "bare", "imitation")
TREES = 128
SEED = 76230
KINDS = (
    "cast",
    "activate",
    "pass",
    "land",
    "ChooseCards",
    "May",
    "ChooseModes",
    "ChooseTarget",
    "DeclareAttackers",
    "DeclareBlockers",
)
PHASES = (2, 3, 4, 5, 6, 7, 10, 11)


def encode(old, new, phase, reply, turn, duplicate, text):
    """The same fixed schema serves recorded and live menus. No card or deck identities."""
    t = text.lower()
    return [
        *[old == k for k in KINDS],
        *[new == k for k in KINDS],
        *[phase == h for h in PHASES],
        bool(reply),
        bool(duplicate),
        min(20, turn) / 20,
        turn <= 4,
        turn >= 10,
        "type: instant" in t,
        "type: land" in t,
        "creature" in t,
        "shuffle" in t,
        "search your library" in t,
        "draw" in t,
        "target" in t,
        "until end of turn" in t,
        old == "cast" and new == "pass",
        old == "pass" and new == "activate",
        old == "activate" and new == "pass",
    ]


def observation(row, choices, texts):
    r = public(row)
    check(
        len(choices) >= 2
        and len(set(choices)) == len(choices)
        and choices[0] == r["base"]
        and all(0 <= i < bytes.fromhex(r["x"])[4] for i in choices),
        "bad menu",
    )
    if r["ask"] == "Priority":
        options, phase, reply = priority(r)
        teacher = options[choices[0]]
        return [
            encode(
                teacher[0],
                options[i][0],
                phase,
                reply,
                r["turn"],
                teacher == options[i] and teacher[1] > 0,
                texts[teacher[1]] if teacher[1] else "",
            )
            for i in choices[1:]
        ]
    return [
        encode(r["ask"], r["ask"], None, None, r["turn"], False, "")
        for _ in choices[1:]
    ]


def features(x, t, context, arm):
    check(arm in ARMS, "bad allocation mode")
    a = design(x, t)
    check(np.isfinite(a).all(), "invalid forecast")
    if arm == "bare":
        return a
    b = np.asarray(context, float)
    check(
        b.shape == (len(a), len(encode("", "", None, None, 0, False, "")))
        and np.isfinite(b).all(),
        "bad context",
    )
    return np.column_stack((a, b))


def predict(forest, z):
    """Vectorized evaluation of exported ExtraTrees without deserializing Python objects."""
    z = np.asarray(z, np.float32)
    split, left, right, limits, leaf = [
        forest[k] for k in ("feature", "left", "right", "cut", "leaf")
    ]
    check(
        z.ndim == 2
        and np.isfinite(z).all()
        and split.shape == left.shape == right.shape == limits.shape
        and split.shape == (len(leaf),)
        and leaf.shape[1] == 4,
        "invalid trees",
    )
    idx = np.broadcast_to(forest["start"], (len(z), len(forest["start"]))).copy()
    for _ in range(12):
        f = split[idx]
        live = f >= 0
        if not live.any():
            return leaf[idx].mean(1)
        i, j = np.nonzero(live)
        nodes = idx[i, j]
        idx[i, j] = np.where(z[i, f[i, j]] <= limits[nodes], left[nodes], right[nodes])
    raise ValueError("invalid tree depth")


def export(model):
    starts = []
    columns = []
    n = 0
    for m in model.estimators_:
        t = m.tree_
        check(t.max_depth <= 10 and t.value.shape[1:] == (4, 1), "unexpected tree")
        starts.append(n)
        columns.append(
            (
                t.feature,
                t.children_left + n,
                t.children_right + n,
                t.threshold,
                t.value[:, :, 0],
            )
        )
        n += len(t.feature)
    return dict(
        start=np.array(starts),
        **{
            k: np.concatenate(v)
            for k, v in zip(
                ("feature", "left", "right", "cut", "leaf"), zip(*columns), strict=True
            )
        }
    )


def density(pred, arm):
    switch, net, distance, work = pred.T
    check(np.isfinite(pred).all() and (work >= 0).all(), "invalid expected work")
    if arm == "imitation":
        benefit = switch
    else:
        # Signed observed gains are sparse. Shrink them towards the margin-adjusted
        # positive forecast on the same decision.
        benefit = 0.5 * net + 0.5 * distance
    return benefit / work.clip(0.25, 2.0)


def allocate(x, t, context, model, rule):
    z = features(x, t, context, rule["arm"])
    q = density(predict(model, z), rule["arm"])
    v, e = pairs(x, t)
    distinct = (np.abs(v[:, 0] - v[:, 1]) > TOL).any(1)
    vote = (distinct & (q >= rule["cutoff"])).reshape(len(e), -1)
    return e.any(1) | vote.any(1), q


def fit(x, t, context, group, allowed, deep, preview, ref, gap, y, arm):
    from sklearn.ensemble import ExtraTreesRegressor

    cal = group % 4 == 0
    v, e = pairs(x, t)
    check(e.shape[1] == 2, "expected decisions in pairs")
    must = allowed & e.any(1)
    possible = allowed & ~must & (np.abs(v[:, 0] - v[:, 1]) > TOL).any(1)
    tr = possible & ~cal
    z = features(x, t, context, arm)
    used = (deep - preview)[tr]
    work = (used / used.mean(0)).mean(1)
    approve = gap[tr] >= MARGIN
    targets = np.column_stack(
        (approve, approve * y[tr], np.maximum(gap[tr] - MARGIN, 0), work)
    )
    if arm == "imitation":
        targets[:, 1:3] = 0
    learner = ExtraTreesRegressor(
        n_estimators=TREES,
        random_state=SEED,
        n_jobs=1,
        max_depth=10,
        min_samples_leaf=10,
        max_features=0.65,
    )
    learner.fit(z[tr], targets)
    model = export(learner)
    exported = predict(model, z)
    check(
        np.allclose(learner.predict(z), exported, rtol=0, atol=1e-12), "export mismatch"
    )
    q = density(exported, arm)
    cutoff, report = calibrate(
        q[cal],
        allowed[cal],
        must[cal],
        possible[cal],
        preview[cal],
        deep[cal],
        ref[cal],
    )
    rule = dict(
        arm=arm,
        cutoff=cutoff,
        report=report,
        fitted=int(tr.sum()),
        positive=int(approve.sum()),
    )
    chosen, _ = allocate(x[cal], t[cal], context[cal], model, rule)
    costs = np.where(chosen[:, None], deep[cal], preview[cal]) * allowed[cal, None]
    check(np.array_equal(costs.sum(0), report["used"]), "incorrect calibration")
    return model, rule
