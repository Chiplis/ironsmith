"""Public features for the opponent's unrevealed hand. No hand labels here."""

from functools import lru_cache
from pathlib import Path
import json
import numpy as np
from jepa_features import BATTLE, unpack
from jepa_posterior import inputs, roles
from jepa_curve import cost, mana

HAND = 2


@lru_cache(maxsize=1)
def colors():
    text = json.loads(Path("texts.json").read_text())
    supply, demand = [], []
    for name in [""] + json.loads(Path("names.json").read_text()):
        line = text.get(name, "")
        possible = mana(line)
        required = cost(line)
        supply.append([s in possible for s in "WUBRG"])
        demand.append([required.count(s) for s in "WUBRG"])
    return np.array(supply, dtype="f"), np.array(demand, dtype="f")


def observed(raw):
    """Model input depends only on the specified viewer's observation."""
    d = unpack(raw)
    n, c, k, v = d["nums"], d["cats"], d["kind"], d["card"]
    batch = np.arange(len(raw))
    me = 1 + n[:, 1:3, 18].argmax(1)
    foe = 3 - me
    slots = n[batch, foe]
    revealed = (
        (c[:, :, 0] == HAND) & (c[:, :, 1] == 2) & ((k == 3) | ((k == 4) & (v > 0)))
    )
    unknown = (slots[:, 12] * 8).round().astype(int) - revealed.sum(1)
    i, j, names, old, _, _ = inputs(raw)
    copies = np.rint(n[i, j, 0] * 4).astype(int)
    total = np.bincount(i, weights=copies, minlength=len(raw))
    field = (k == 3) & (c[:, :, 0] == BATTLE)
    their = field & (c[:, :, 2] == 2)
    ours = field & (c[:, :, 2] == 1)
    land = their & (n[:, :, 8] > 0)
    ready = land & (n[:, :, 76] == 0)
    sources, need = colors()
    can_make = sources[v]
    mv = roles()[names, 6] * 5
    context = []
    for group in (land, ready):
        production = (group[:, :, None] * can_make).sum(1)[i]
        missing = (need[names] - production).clip(min=0).sum(1)
        slack = group.sum(1)[i] - mv
        context.extend(
            (
                missing > 0,
                missing / 3,
                (slack >= 0) & (missing == 0),
                (slack == 0) & (missing == 0),
            )
        )
    for group in (ours, their):
        bodies = group & (n[:, :, 5] > 0)
        context.extend(
            (
                bodies.any(1)[i],
                bodies.sum(1)[i] / 5,
                (n[:, :, 0] * bodies).sum(1)[i] / 2,
                (n[:, :, 0] * bodies).max(1)[i],
                (group & (n[:, :, 4] > 0)).any(1)[i],
            )
        )
    for z in (
        slots[:, 22],
        slots[:, 4],
        slots[:, 23],
        slots[:, 13],
        n[batch, me, 0],
        n[batch, me, 12],
    ):
        context.append(z[i])
    # Compare the remaining count and mana curve with other candidates, weighted by copies.
    for tag in (0, 1, 2, 6):
        mean = np.bincount(
            i, weights=roles()[names, tag] * copies, minlength=len(raw)
        ) / np.maximum(total, 1)
        context.append(mean[i])
    x = np.column_stack([old, *context]).clip(-3, 3).astype("f")
    start = np.r_[0, np.bincount(i, minlength=len(raw)).cumsum()]
    result = []
    for b in batch:
        sl = slice(start[b], start[b + 1])
        visible = tuple(map(int, v[b, revealed[b]]))
        ok = (
            len(set(names[sl])) == len(names[sl])
            and total[b] == round(float(slots[b, 24] * 64))
            and (copies[sl] > 0).all()
            and 0 not in visible
            and not raw[b][5]
        )
        result.append(
            dict(
                names=names[sl],
                copies=copies[sl],
                x=x[sl],
                width=old.shape[1],
                seat=int(me[b] - 1),
                known=visible,
                unknown=int(unknown[b]),
                complete=bool(ok),
                turn=round(float(n[b, 0, 0] * 16)),
            )
        )
    return result
