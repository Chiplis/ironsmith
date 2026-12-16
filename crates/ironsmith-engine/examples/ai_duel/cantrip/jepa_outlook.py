"""Estimate the value of a missed opportunity over several full rounds."""

import random
import numpy as np
from jepa_worlds import UNSAMPLEABLE


def shortlist(probe):
    # This stage operates strictly after the ordinary search declines a move.
    if probe["chosen"] != probe["choices"][0] or "follow" in probe:
        return None
    rows = [t["values"] for t in probe["trials"] if "values" in t]
    if not rows:
        return None
    v = np.asarray(rows)
    if v.shape != (len(rows), len(probe["choices"])) or not np.isfinite(v).all():
        raise ValueError("incomplete screen")
    # Look for long-term advantages that are hard to recognize at the next
    # turn boundary. Give a trailing player more room to sacrifice material.
    odds = v[:, 0].mean()
    if odds > 0.58:
        return None
    delta = v - v[:, :1]
    best = None
    for i, name in enumerate(probe["names"][1:], 1):
        if name == "Pass" or name == "Done":
            continue
        if delta[:, i].mean() < (-0.12 if odds < 0.30 else -0.045):
            continue
        if (
            np.all(abs(delta[:, i]) < 1e-6)
            and probe["ask"] == "Priority"
            and not name.startswith(("ActivateAbility ", "PlayLand "))
        ):
            continue
        key = (float(delta[:, i].mean() + 0.15 * delta[:, i].std()), -i)
        if best is None or key > best:
            best = key
    return -best[1] if best else None


def improves(deltas):
    """Paired gains must exceed both the minimum gain and sampling noise."""
    d = np.asarray(deltas, dtype=float)
    if d.ndim != 1 or not np.isfinite(d).all() or (abs(d) > 1).any():
        raise ValueError("invalid paired deltas")
    if len(d) < 4:
        return False
    # Remove the strongest draw as a check against a single lucky topdeck.
    return bool(
        (d.sum() - d.max()) > 0
        and d.mean() > max(0.042, 0.85 * d.std(ddof=1) / np.sqrt(len(d)))
    )


def explore(pilot, host, probe):
    base = probe["choices"][0]
    if pilot.cost["outlooks"] >= 6 or probe["turn"] == getattr(
        pilot, "outlook_turn", None
    ):
        return base
    i = shortlist(probe)
    if i is None:
        return base
    pilot.outlook_turn = probe["turn"]
    pilot.cost["outlooks"] += 1
    choices = [base, probe["choices"][i]]
    depth = 5
    rng = random.Random("outlook-v1:" + probe["observation"])
    check = dict(choices=choices, horizon=depth, trials=[])
    probe["outlook"] = check
    gains = []
    for _ in range(8):
        salt = rng.getrandbits(56)
        states = host.ask("conditioned", salt, choices, depth, {})
        if isinstance(states, dict):
            check["trials"].append(dict(salt=salt, error=states["error"]))
            if (
                states["error"] in UNSAMPLEABLE
                or states["error"] == "long priority window"
            ):
                break
            continue
        if len(states) != 2:
            raise ValueError("lost an outlook branch")
        v = pilot.policy.rater.values(states, pilot.seat)
        gains.append(float(v[1] - v[0]))
        pilot.cost["paired"] += 1
        check["trials"].append(
            dict(salt=salt, values=v.tolist(), terminal=["winner" in s for s in states])
        )
        if len(gains) == 2 and max(gains) < 0.01:
            break
        if len(gains) == 4 and (sum(gains) <= 0 or min(gains) > 0.04):
            break
        if len(gains) == 6:
            break
    if not improves(gains):
        return base
    probe["initial"] = {
        k: probe[k] for k in ("choices", "trials", "horizon", "names", "chosen")
    }
    probe.update(probe.pop("outlook"))
    probe.update(
        names=[probe["names"][j] for j in (0, i)], chosen=choices[1], outlook_win=True
    )
    pilot.cost["outlook_changes"] += 1
    pilot.cost["overrides"] += 1
    return choices[1]
