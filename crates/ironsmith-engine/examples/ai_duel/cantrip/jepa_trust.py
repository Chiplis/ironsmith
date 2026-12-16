"""Learn which sampled comparisons are reliable enough to override v115."""

import numpy as np
from jepa_allocation import observation
from jepa_breadth import options
from jepa_frontier import check
from jepa_distance import public
from jepa_resample import FIVE
from jepa_path_player import MARGIN, FLOOR
from jepa_worlds import fingerprint
from jepa_swing import predict

ARMS = ("full", "menu", "votes", "trajectory")
RULES = ("resolve", "veto")


def summary(path):
    """Five matched turn boundaries from a conditioned draw. Never use live outcomes."""
    x = np.asarray(path["x"], float)
    ends = np.asarray(path["end"])
    check(
        x.ndim == 3
        and x.shape[0] == 2
        and x.shape[2] == 3
        and 1 <= x.shape[1] <= 5
        and ends.dtype == np.bool_
        and ends.shape == x.shape[:2]
        and np.isfinite(x).all()
        and x.min() >= 0
        and x.max() <= 1
        and (x.shape[1] == 5) == (path["stopped"] is None)
        and not np.any(ends[:, :-1] & ~ends[:, 1:]),
        "invalid paired path",
    )
    gap = x[1] - x[0]
    diff = gap.mean(axis=1)
    # Keep magnitudes bounded so a single simulated terminal cannot swamp the fit.
    curve = np.tanh(diff / 0.12)
    return np.array(
        [
            *np.tanh(gap[0] / 0.12),
            *np.tanh(gap[-1] / 0.12),
            *np.tanh(gap.mean(0) / 0.12),
            curve.min(),
            curve.max(),
            curve.mean(),
            curve.std(),
            np.sign(diff).mean(),
            np.tanh((diff[-1] - diff[0]) / 0.12),
            np.tanh(gap.std(1).mean() / 0.12),
            float(x[0, 0].mean()),
            float(x[0, -1].mean()),
            float(x[1, -1].mean()),
            x.shape[1] / 5,
            *ends[:, -1],
            ends.all(axis=0).any(),
        ],
        float,
    )


def vote(gaps, changed):
    check(
        len(gaps) <= 2 and np.isfinite(gaps).all() and all(-1 <= v <= 1 for v in gaps),
        "invalid comparisons",
    )
    ok = len(gaps) == 2 and min(gaps) >= FLOOR and sum(gaps) / 2 >= MARGIN
    check(ok == changed, "inconsistent change")
    values = np.tanh(np.asarray(gaps, float) / 0.10)
    a, b = list(values) + [0.0] * (2 - len(values))
    return np.array([a, b, min(a, b), max(a, b), abs(a - b), len(gaps) == 2, ok], float)


def extract(row, texts, record, answer):
    """Only use the visible menu and forecasts obtained by the existing searches."""
    visible = public(row)
    choices = record["choices"]
    check(
        len(choices) == 2 and fingerprint(visible) == record["observation"],
        "stale forecasts",
    )
    context = np.asarray(observation(visible, choices, texts)[0], float)
    allowed = choices[1] in options(visible)[3]
    fixed = record["arms"][FIVE]
    a = fixed["status"] == "change"
    b = answer["methods"]["both"] == "change"
    events = [e for e in record["samples"] if FIVE in e.get("traces", {})]
    ballots = [e for e in answer["events"] if "votes" in e]
    check(len(events) == len(fixed["gaps"]), "different number of samples")
    for e, v in zip(events, ballots):
        check(e["salt"] == v["salt"], "mismatched world")
    check(
        len({e["salt"] for e in events}) == len(events)
        and len({v["salt"] for v in ballots}) == len(ballots),
        "repeated draw",
    )
    f = vote(fixed["gaps"], a)
    adaptive = [v["votes"]["forecast"] for v in ballots]
    s = vote([v["gap"] for v in adaptive], b)
    # A search may stop after one draw. Do not manufacture a second observation.
    obs = [summary(e["traces"][FIVE]) for e in events]
    check(not (a or b) or obs, "change without a path")
    if not obs:
        return None
    details = np.hstack(
        [f, s, [v["used"] / 9 for v in adaptive] + [0.0] * (2 - len(adaptive))]
    )
    paths = np.asarray(obs)
    curve = np.hstack((paths.mean(0), np.ptp(paths, 0)))
    blocks = {"menu": context, "votes": details, "trajectory": curve}
    return dict(
        five=allowed and a,
        stop=allowed and b,
        allowed=allowed,
        x={**blocks, "full": np.concatenate(list(blocks.values()))},
    )


def decide(five, stop, logit, rule):
    check(rule in RULES and np.isfinite(logit), "invalid rule")
    return bool((rule == "resolve" and five and stop) or ((five or stop) and logit > 0))


def choose(row, texts, record, answer, weights, rule="resolve"):
    features = extract(row, texts, record, answer)
    if features is None:
        return row["base"]
    p = predict(features["x"]["full"][None], weights)[0]
    return record["choices"][int(decide(features["five"], features["stop"], p, rule))]
