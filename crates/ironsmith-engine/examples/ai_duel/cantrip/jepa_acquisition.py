"""Train-only proposal improvements. No true deal or outcome in live search."""

from collections import Counter
import numpy as np
import torch

from jepa_card_player import visible
from jepa_impact import FAMILIES

# The initial acquisition trial uses a plain impact score and binary
# boundary equality. Generation two spends less work on short branches.
BUDGET = ((0, 32), (1, 10), (3, 6), (152, 5))


def family_rates(x, y, weights):
    """Pool infrequent transitions toward the average rate of a changed result."""
    # Public features have turn, seat and width, then two one-hot action types.
    k = len(FAMILIES)
    indicator = x[:, 3 : 3 + 2 * k].reshape(len(x), 2, k)
    if not np.allclose(indicator.sum(axis=2), 1):
        raise ValueError("unknown action kind")
    ids = indicator.argmax(axis=2)
    exposure = Counter()
    changes = Counter()
    for (a, b), label, w in zip(ids, y, weights, strict=True):
        key = FAMILIES[a] + "/" + FAMILIES[b]
        exposure[key] += float(w)
        changes[key] += float(w) * (label != 2)
    mean = (1 + sum(changes.values())) / (2 + sum(exposure.values()))
    rates = {
        key: float((changes[key] + 20 * mean) / (count + 20))
        for key, count in exposure.items()
    }
    return dict(mean=float(mean), rates=rates)


def shortlist(rows, prior):
    # Give menus with many nearly identical options a smaller per-option
    # share. No action is excluded by the prior.
    menus = Counter((r["row"]["index"], r["actions"]) for r in rows.values())
    for r in rows.values():
        key = "/".join(r["actions"])
        n = menus[(r["row"]["index"], r["actions"])]
        rate = prior["rates"].get(key, prior["mean"])
        r["family_rate"] = rate
        r["priority"] = float((rate / prior["mean"]) ** 1.6 / np.sqrt(n))


def priority(row, prior, winner):
    # The predictor never sees who won. Offline, select the relevant
    # component of its prediction when comparing similar questions.
    rescue, harm, _, sd, cost, combined = row["impact"]
    if winner is None:
        return combined
    value = harm if row["row"]["actor"] == winner else rescue
    ratio = row["family_rate"] / prior["mean"]
    return float(np.sqrt(ratio) * (value + 0.5 * sd + 0.005) / np.sqrt(cost))


@torch.inference_mode()
def rescore(net, rows, ids, blobs, winner):
    # Only the collector has the observed reference boundary. Use the
    # same acting seat on both lines. A missing reference after an early
    # terminal is evidence of survival, not a synthetic observation.
    slots = {}
    pairs = []

    def intern(index, seat):
        return slots.setdefault((blobs[index], seat), len(slots))

    for i in ids:
        r = rows[i]
        seat = r["row"]["actor"]
        v = r["views"][-1]
        if v["same"] or winner is None:
            continue
        alt = intern(v["x"], seat)
        ref = None if v["reference"] is None else intern(v["reference"], seat)
        pairs.append((i, alt, ref, seat != winner))
    if not pairs:
        return
    raw, seats = zip(*slots)
    tokens = visible(list(raw), np.array(seats))
    pred = net.value(net.encoder(tokens)[1]).sigmoid().flatten().cpu().numpy()
    if not np.isfinite(pred).all():
        raise ValueError("nonfinite boundary value")
    for i, alt, ref, loser in pairs:
        r = rows[i]
        a = float(pred[alt])
        b = float(pred[ref]) if ref is not None else float(not loser)
        direction = 1 if loser else -1
        delta = direction * (a - b)
        chance = a if loser else 1 - a
        # Avoid eliminating moves where the small pilot is miscalibrated.
        v = r["views"][-1]
        v["leaf"] = a
        v["base_value"] = b
        r["priority"] *= float(np.exp(np.clip(5 * delta + 1.5 * (chance - 0.5), -2, 2)))
