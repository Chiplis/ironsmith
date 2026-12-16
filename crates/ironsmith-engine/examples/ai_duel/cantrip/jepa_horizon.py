"""Test an advantage again one full round later with the same hidden draws."""

import numpy as np


def trajectory_choice(scores, originally_chosen, margin):
    """Each world contains the initial score change and a later change."""
    d = np.asarray(scores, dtype=float)
    if d.shape != (2, 2) or not np.isfinite(d).all():
        raise ValueError("two horizons in two worlds required")
    now, later = d.T
    blended = 0.35 * now + 0.65 * later
    if originally_chosen:
        # A single lucky topdeck should not undo a stable early improvement.
        return bool(
            not (
                (later.max() < -0.005 and blended.mean() < 0)
                or (
                    later.min() < -0.08
                    and later.mean() < -0.035
                    and blended.mean() < margin / 2
                )
            )
        )
    # Only extend play beyond the teacher if the later gains replicate.
    return bool(
        later.min() >= margin / 2 and blended.min() >= 0 and blended.mean() >= margin
    )


def candidate(probe):
    if (
        "follow" in probe
        or "screen" in probe
        or "origin" in probe
        or probe["horizon"] > 2
        or not probe["names"]
    ):
        return None
    trials = [t for t in probe["trials"] if "values" in t]
    if len(trials) != 2:
        return None
    v = np.asarray([t["values"] for t in trials])
    if v.shape != (2, len(probe["choices"])) or not np.isfinite(v).all():
        raise ValueError("invalid trajectory screen")
    delta = v - v[:, :1]
    selected = probe["choices"].index(probe["chosen"])
    if selected:
        if delta[:, selected].min() >= 0.06 or v[:, selected].min() >= 0.995:
            return None
        return selected, trials
    # A promising short alternative was rejected because its advantage
    # depended on the sampled hand. Verify after both sides have played.
    gain = delta.mean(0)
    rival = int(gain[1:].argmax()) + 1
    if gain[rival] < 0.005 or delta[:, rival].max() < 0.025 or v[:, 0].mean() > 0.8:
        return None
    return rival, trials


def review(pilot, host, probe):
    """Use the original salts to isolate time from hidden-card variation."""
    original = probe["chosen"]
    if pilot.cost["rounds"] >= 8:
        return original
    plan = candidate(probe)
    if plan is None:
        return original
    j, source = plan
    pair = [probe["choices"][i] for i in (0, j)]
    review = dict(
        choices=pair, horizon=probe["horizon"] + 2, trials=[], original=original
    )
    pilot.cost["rounds"] += 1
    probe["round"] = review
    changes = []
    for trial in source:
        salt = trial["salt"]
        states = host.ask("conditioned", salt, pair, review["horizon"], {})
        if isinstance(states, dict):
            review["trials"].append(dict(salt=salt, error=states["error"]))
            return original
        v = pilot.policy.rater.values(states, pilot.seat)
        if len(v) != 2 or not np.isfinite(v).all():
            raise ValueError("lost trajectory")
        pilot.cost["paired"] += 1
        short = trial["values"]
        changes.append([short[j] - short[0], float(v[1] - v[0])])
        review["trials"].append(
            dict(salt=salt, values=v.tolist(), terminal=["winner" in s for s in states])
        )
    was_chosen = original != pair[0]
    keep = trajectory_choice(changes, was_chosen, pilot.policy.cfg["margin"])
    if keep != was_chosen:
        pilot.cost["overrides"] += int(keep) - int(was_chosen)
        pilot.cost["found_late" if keep else "reversed_late"] += 1
        probe["chosen"] = pair[int(keep)]
    return probe["chosen"]
