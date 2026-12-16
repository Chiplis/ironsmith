"""Check early spell order and future colored mana against the teacher."""

from functools import lru_cache
import json
from pathlib import Path
import random

import numpy as np
from jepa_advantage import describe
from jepa_curve import cost, mana, land
from jepa_features import unpack, CAST, PASS, STACK, BATTLE
from jepa_worlds import fingerprint, UNSAMPLEABLE


def payable(symbols, sources):
    """Assign colored costs to distinct lands, then pay generic mana."""
    generic = 0
    pips = []
    for s in symbols:
        if s in ("X", "Y", "Z") or "/P" in s:
            continue
        if s.isdigit():
            generic += int(s)
        else:
            pips.append(set(s.split("/")))
    if generic + len(pips) > len(sources):
        return False
    # Augmenting paths let a dual land move from one pip to another.
    assigned = {}

    def match(i, seen):
        for j, source in enumerate(sources):
            if j in seen or not pips[i].intersection(source):
                continue
            seen.add(j)
            if j not in assigned or match(assigned[j], seen):
                assigned[j] = i
                return True
        return False

    return all(match(i, set()) for i in range(len(pips)))


@lru_cache(maxsize=1)
def vocabulary():
    texts = json.loads(Path("texts.json").read_text())
    names = ["unknown"] + json.loads(Path("names.json").read_text())
    return [
        (mana(t) if land(t) else None, cost(t))
        for t in (texts.get(name, "") for name in names)
    ]


def inventory(row, seat):
    if "truth" in row or ("winner" not in row and row.get("actor") != seat):
        raise ValueError("bad development perspective")
    if "winner" in row:
        return 0.0
    d = unpack([bytes.fromhex(row["x"])])
    c, n, k = d["cats"][0], d["nums"][0], d["kind"][0]
    sources, available, lands, spells = [], [], [], []
    vocab = vocabulary()
    for i in np.flatnonzero(k == 3):
        source, symbols = vocab[d["card"][0, i]]
        if c[i, 0] == BATTLE and c[i, 2] == 1 and n[i, 8] > 0:
            sources.append(source or frozenset("C"))
            if not n[i, 76]:
                available.append(sources[-1])
        if c[i, 0] == 2 and c[i, 1] == 1:
            if source:
                lands.append(source)
            elif symbols:
                spells.append(symbols)
    now = sum(payable(s, available) for s in spells)
    untap = sum(payable(s, sources) for s in spells)
    next_land = max(
        [untap] + [sum(payable(s, [*sources, l]) for s in spells) for l in lands]
    )
    # A small adjustment favors retaining live options over stranded cards.
    return (
        0.012 * min(now, 2)
        + 0.014 * min(untap, 2)
        + 0.010 * min(next_land, 2)
        - 0.018 * min(3, len(spells) - next_land)
    )


def options(row, names):
    if "truth" in row:
        raise ValueError("hidden labels")
    if row["ask"] != "Priority" or row["turn"] > 8:
        return []
    raw = bytes.fromhex(row["x"])
    d = unpack([raw])
    c, n, k = d["cats"][0], d["nums"][0], d["kind"][0]
    if (
        not n[1:3, 18] @ n[1:3, 19]
        or c[0, 3] not in (2, 3, 4, 10)
        or ((k == 3) & (c[:, 0] == STACK)).any()
    ):
        return []
    start, count = raw[3:5]
    base = row["base"]
    kind = c[start : start + count, 8]
    if not (kind[base] in (1, CAST, 3) or c[start + base, 7] == PASS):
        return []
    seen = set()
    picks = []
    for i in [base, *range(count)]:
        if kind[i] in (1, CAST, 3):
            tag = (describe(row, i, names), float(n[start + i, 11]))
            if tag not in seen and i != base:
                picks.append(i)
            seen.add(tag)
        elif c[start + i, 7] == PASS and kind[base] in (CAST, 3):
            picks.append(i)
    return picks[:6]


def assess(pilot, h, row, index):
    base = row["base"]
    policy = pilot.policy
    moves = options(row, policy.names)
    if not moves:
        return base
    choices = [base, *moves]
    names = [describe(row, i, policy.names) for i in choices]
    tag = (row["turn"], tuple(sorted(names)))
    if tag in pilot.early:
        return base
    pilot.early.add(tag)
    probe = dict(
        index=index,
        turn=row["turn"],
        ask="Priority",
        choices=choices,
        names=names,
        chosen=base,
        horizon=2,
        observation=fingerprint(row),
        trials=[],
        development=True,
    )
    rng = random.Random("develop-v1:" + probe["observation"])
    scores = []
    for _ in range(4):
        salt = rng.getrandbits(56)
        states = h.ask("conditioned", salt, choices, 2, {})
        if isinstance(states, dict):
            err = states["error"]
            probe["trials"].append(dict(salt=salt, error=err))
            if err == "long priority window":
                pilot.exhausted_turn = row["turn"]
            if err in UNSAMPLEABLE or err == "long priority window":
                break
            continue
        if len(states) != len(choices):
            raise ValueError("incomplete development comparison")
        values = policy.rater.values(states, pilot.seat)
        bonus = np.asarray([inventory(s, pilot.seat) for s in states])
        corrected = np.asarray(
            [
                v if "winner" in s else np.clip(v + b, 0.005, 0.995)
                for s, v, b in zip(states, values, bonus)
            ]
        )
        scores.append(corrected - corrected[0])
        pilot.cost["paired"] += 1
        probe["trials"].append(
            dict(
                salt=salt,
                values=corrected.tolist(),
                raw=values.tolist(),
                liquidity=bonus.tolist(),
            )
        )
        if len(scores) == 1 and max(scores[0]) < 0.016:
            break
        if len(scores) == 3:
            delta = np.stack(scores)
            gain = delta.mean(0)
            gain[(delta.min(0) < -0.03) | ((delta > 0.01).sum(0) < 2)] = -np.inf
            j = int(gain.argmax())
            if gain[j] >= policy.cfg["margin"]:
                probe["chosen"] = choices[j]
                pilot.cost["overrides"] += 1
                pilot.cost["developed"] += 1
            break
    if pilot.probes and pilot.probes[-1]["index"] == index:
        if probe["chosen"] == base:
            pilot.probes[-1]["development_check"] = probe
            return base
        probe["initial"] = pilot.probes.pop()
    pilot.probes.append(probe)
    return probe["chosen"]
