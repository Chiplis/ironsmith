"""Review a short search by finishing both moves on matched simulated deals."""

import random

import numpy as np

from jepa_worlds import UNSAMPLEABLE

LIMIT = 32


def candidate(p):
    """Select uncertain tactical decisions or competing ways to develop."""
    rows = [t["values"] for t in p["trials"] if "values" in t]
    if not rows or "follow" in p or "screen" in p:
        return None
    v = np.asarray(rows)
    if v.shape != (len(rows), len(p["choices"])) or not np.isfinite(v).all():
        raise ValueError("invalid local comparison")
    if p["chosen"] != p["choices"][0]:
        j = p["choices"].index(p["chosen"])
        # Leave large, consistent improvements to the original planner.
        if (v[:, j] - v[:, 0]).min() >= 0.10:
            return None
        return j
    if v[:, 0].mean() > 0.72 or p["ask"] == "May":
        return None
    diff = v - v[:, :1]
    options = []
    for j, name in enumerate(p["names"][1:], 1):
        delta = diff[:, j]
        # Skip indistinguishable play orders and missed land drops.
        if (abs(delta) < 1e-6).all() or name == "Done":
            continue
        if p["names"][0].startswith("PlayLand ") and name == "Pass":
            continue
        if delta.mean() > -0.085:
            options.append((delta.mean() + 0.25 * delta.std(), -j))
    return -max(options)[1] if options else None


def decide(initial, outcomes):
    """Use identical continuation policies. Count only outright victories."""
    if len(outcomes) < 3:
        return initial
    delta = sum(b - a for a, b in outcomes)
    if delta >= 1:
        return 1
    if delta <= -1:
        return 0
    return initial


def stop(outcomes):
    if len(outcomes) < 3:
        return False
    differences = [b - a for a, b in outcomes]
    return len(outcomes) >= 5 or not any(differences) or abs(sum(differences)) >= 2


def scores(winners, seat):
    if len(winners) != 2 or any(w not in (0, 1, None) for w in winners):
        raise ValueError("invalid simulated finish")
    return [int(w == seat) for w in winners]


def review(pilot, host, p):
    if pilot.cost["duels"] >= 7 or pilot.cost["duels"] >= p["turn"] + 1:
        return p["chosen"]
    j = candidate(p)
    if j is None:
        return p["chosen"]
    pilot.cost["duels"] += 1
    steps = [0, j]
    choices = [p["choices"][i] for i in steps]
    initial = choices.index(p["chosen"])
    rng = random.Random("endings-v1:" + p["observation"])
    trials, outcomes = [], []
    for _ in range(7):
        salt = rng.getrandbits(56)
        pair = host.ask("endings", salt, choices, LIMIT, {})
        if isinstance(pair, dict):
            trials.append(dict(salt=salt, error=pair["error"]))
            if pair["error"] in UNSAMPLEABLE or pair["error"] == "long priority window":
                break
            continue
        winners = [r["winner"] for r in pair]
        values = scores(winners, pilot.seat)
        trials.append(
            dict(
                salt=salt,
                values=values,
                winners=winners,
                turns=[r["turn"] for r in pair],
            )
        )
        outcomes.append(values)
        pilot.cost["paired"] += 1
        pilot.cost["finishes"] += 1
        if stop(outcomes):
            break
    selected = decide(initial, outcomes)
    record = dict(choices=choices, trials=trials, horizon=LIMIT)
    if initial != selected:
        pilot.cost["overrides"] += selected - initial
        pilot.cost["terminal_changes" if selected else "terminal_vetoes"] += 1
        p["initial"] = {
            key: p[key] for key in ("names", "choices", "chosen", "trials", "horizon")
        }
        p.update(record, chosen=choices[selected], names=[p["names"][i] for i in steps])
    p["endings"] = record
    return p["chosen"]


def verify(p, seat):
    start = dict(p, **p.get("initial", {}))
    j = candidate(start)
    check = p["endings"]
    choices = check["choices"]
    if (
        not j
        or check["horizon"] != LIMIT
        or choices != [start["choices"][i] for i in (0, j)]
        or not 1 <= len(check["trials"]) <= 7
    ):
        raise ValueError("unsupported terminal comparison")
    outcomes = []
    rng = random.Random("endings-v1:" + p["observation"])
    for trial in check["trials"]:
        if stop(outcomes) or trial["salt"] != rng.getrandbits(56):
            raise ValueError("invalid paired sampling")
        if "error" in trial:
            if "values" in trial:
                raise ValueError("failed sample scored")
            continue
        if (
            len(trial["turns"]) != 2
            or any(not p["turn"] <= t < p["turn"] + LIMIT for t in trial["turns"])
            or trial["values"] != scores(trial["winners"], seat)
        ):
            raise ValueError("invalid terminal score")
        outcomes.append(trial["values"])
    expected = choices[decide(choices.index(start["chosen"]), outcomes)]
    if expected != p["chosen"] or (
        expected != start["chosen"] and any(p[k] != check[k] for k in check)
    ):
        raise ValueError("terminal decision mismatch")
