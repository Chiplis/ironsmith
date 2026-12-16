"""Combine matched turn-boundary values before pruning a legal alternative."""

from collections import Counter
import random

import numpy as np


def vector(values, n):
    v = np.asarray(values, dtype=float)
    if (
        v.shape != (n,)
        or n < 2
        or not np.isfinite(v).all()
        or (v < 0).any()
        or (v > 1).any()
    ):
        raise ValueError("invalid temporal scores")
    return v


def check_boundary(turn, boundary, turns, terminal, values):
    if not len(terminal) == len(turns) == len(values):
        raise ValueError("misaligned temporal forecasts")
    for t, done, value in zip(turns, terminal, values):
        if (
            type(done) != bool
            or not turn <= t <= boundary
            or (not done and t != boundary)
        ):
            raise ValueError("wrong temporal boundary")
        if done and value not in (0.0, 0.5, 1.0):
            raise ValueError("nonterminal score for finished game")


def combine(record, turn, choices, salt, variant):
    """Audit and reconstruct the score used for one paired hidden draw."""
    if (
        variant not in ("temporal", "temporal-far")
        or record["salt"] != salt
        or record["choices"] != choices
        or not 0 <= salt < 2**56
        or len(set(choices)) != len(choices)
    ):
        raise ValueError("changed temporal comparison")
    early = vector(record["near"], len(choices))
    if record["kind"] in ("terminal", "equal", "unavailable"):
        if ("far" in record) or (record["kind"] == "unavailable") != bool(
            record.get("error")
        ):
            raise ValueError("invalid temporal fallback")
        return early
    if record["kind"] != "paired" or "error" in record:
        raise ValueError("unknown temporal evidence")
    far = vector(record["far"], len(choices))
    check_boundary(turn, turn + 3, record["turns"], record["terminal"], far)
    # If any branch terminates, compare the whole set at the later
    # boundary. Never dilute a real outcome with an earlier estimate.
    return (
        far
        if variant == "temporal-far" or any(record["terminal"])
        else (early + far) / 2
    )


def score(pilot, host, probe, trial):
    """Re-use the conditioning salt for all moves. No extra independent votes."""
    turn = probe["turn"]
    choices = probe["choices"]
    salt = trial["salt"]
    near = vector(trial["values"], len(choices))
    check_boundary(turn, turn + 1, trial["turns"], trial["terminal"], near)
    trace = dict(salt=salt, choices=choices, near=near.tolist())
    if any(trial["terminal"]):
        trace.update(kind="terminal")
    elif np.ptp(near) == 0:
        trace.update(kind="equal")
    else:
        states = host.ask("conditioned", salt, choices, 2, {})
        if isinstance(states, dict):
            trace.update(kind="unavailable", error=states["error"])
        else:
            if len(states) != len(choices):
                raise ValueError("missing temporal branch")
            far = pilot.policy.rater.values(states, pilot.seat)
            trace.update(
                kind="paired",
                far=far.tolist(),
                turns=[s["turn"] for s in states],
                terminal=["winner" in s for s in states],
            )
    pilot.cost["temporal_" + trace["kind"]] += 1
    result = combine(trace, turn, choices, salt, pilot.policy.cfg["value"])
    trial.update(values=result.tolist(), temporal=trace)
    return result


def verify(data, variant):
    """Check every initial screen, including ones later superseded by recovery."""
    seen = Counter()
    for p in data["probes"]:
        q = p.get("screen", p)
        if q["horizon"] != 0:
            if any("temporal" in t for t in q["trials"]):
                raise ValueError("unexpected deep screen")
            continue
        rng = random.Random("turn-v1:" + p["observation"])
        for t in q["trials"]:
            if t["salt"] != rng.getrandbits(56):
                raise ValueError("unexpected conditioning salt")
            if "error" in t:
                if "temporal" in t or "values" in t:
                    raise ValueError("unavailable sample has a score")
                continue
            if "temporal" not in t:
                raise ValueError("missing temporal screen")
            record = t["temporal"]
            turn = p["turn"]
            v = combine(record, turn, q["choices"], t["salt"], variant)
            check_boundary(turn, turn + 1, t["turns"], t["terminal"], record["near"])
            k = record["kind"]
            if (
                (k == "terminal") != any(t["terminal"])
                or (k == "equal")
                != (not any(t["terminal"]) and np.ptp(record["near"]) == 0)
                or not np.array_equal(t["values"], v)
            ):
                raise ValueError("altered temporal score")
            seen["temporal_" + k] += 1
    if {k: v for k, v in data["cost"].items() if k.startswith("temporal_")} != dict(
        seen
    ):
        raise ValueError("wrong temporal accounting")
