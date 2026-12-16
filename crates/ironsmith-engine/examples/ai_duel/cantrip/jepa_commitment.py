"""Replan two mana budgets at each main phase, holding replies through the opponent's turn."""

from dataclasses import dataclass
from functools import lru_cache
from itertools import combinations
import json, re
from pathlib import Path
import numpy as np
from jepa_curve import mana, land, cost
from jepa_develop import payable
from jepa_features import unpack, CAST, PASS, BATTLE, STACK
from jepa_frontier import check
from jepa_intent import role
from jepa_distance import public

PLANS = ("two", "one")
LIMIT = 12


# The planner acts only on an observed menu. It never sends a hypothetical play
# to the engine. Another decision recomputes the entire schedule from scratch.
@dataclass(frozen=True)
class Card:
    name: str
    symbols: tuple
    colors: frozenset
    category: str
    value: float
    tapped: str = ""
    accelerates: frozenset = frozenset()


def card(name, text):
    t = text.lower()
    types = next((line for line in t.splitlines() if line.startswith("type:")), "")
    if land(text):
        delay = ""
        if "enters tapped" in t:
            delay = "slow"
            if "two or fewer other lands" in t:
                delay = "fast"
            if "two or more other lands" in t:
                delay = "late"
        return Card(name, (), mana(text), "land", 0.0, delay)
    c = cost(text)
    if not c or any(s in ("X", "Y", "Z") or "/P" in s for s in c):
        return Card(name, (), frozenset(), "other", 0.0)
    kind = role(t)
    accel = frozenset()
    mv = sum(int(s) if s.isdigit() else 1 for s in c)
    if "creature" in types:
        kind = "body"
        value = 1.35 + 0.35 * mv + 0.25 * ("\nhaste" in t)
        if re.search(r"(?m)^\{T\}: Add ", text):
            accel = mana(text)
    elif kind in ("counter", "remove", "burn", "protect", "pump"):
        value = {
            "counter": 1.12,
            "remove": 1.12,
            "burn": 1.05,
            "protect": 0.65,
            "pump": 0.52,
        }[kind]
    elif any(s in types for s in ("planeswalker", "artifact", "enchantment")):
        kind = "engine"
        value = 1.0 + 0.35 * mv
        if re.search(r"(?m)^\{T\}: Add ", text):
            accel = mana(text)
    elif kind == "dig" or re.search(r"draw (two|three) cards", t):
        kind = "dig"
        value = 0.87 + 0.28 * min(mv, 3)
    else:
        kind = "other"
        value = 0.0
    return Card(name, c, frozenset(), kind, value, accelerates=accel)


@lru_cache(maxsize=1)
def catalog():
    texts = json.loads(Path("texts.json").read_text())
    return tuple(
        card(n, texts.get(n, ""))
        for n in ["unknown"] + json.loads(Path("names.json").read_text())
    )


def ready(c, lands):
    return (
        not c.tapped
        or c.tapped == "fast"
        and lands <= 2
        or c.tapped == "late"
        and lands >= 2
    )


def packages(spells, sources):
    """Exact pip assignment within a set of up to three visible cards."""
    for n in range(1 + min(len(spells), 3)):
        for take in combinations(range(len(spells)), n):
            if payable([pip for i in take for pip in spells[i].symbols], sources):
                yield take


def schedule(spells, lands, active, all_mana, land_count, first, depth):
    """Return the best use of distinct cards. A reserved answer consumes mana and a card."""
    check(depth in PLANS and (first is None or 0 <= first < len(lands)), "invalid plan")
    now = active
    later = all_mana
    if first is not None:
        c = lands[first]
        if ready(c, land_count):
            now += (c.colors,)
        later += (c.colors,)
    options = [later]
    if depth == "two":
        for j, l in enumerate(lands):
            if j != first and ready(l, land_count + int(first is not None)):
                options.append(later + (l.colors,))
    options = list(dict.fromkeys(options))
    by_start = {}
    for take in packages(spells, now):
        score = sum(spells[j].value for j in take)
        after = ()
        if depth == "two":
            left = [j for j in range(len(spells)) if j not in take]
            added = tuple(spells[j].accelerates for j in take if spells[j].accelerates)
            suffix = max(
                (
                    (sum(spells[j].value for j in actions), actions)
                    for sources in options
                    for subset in packages(
                        tuple(spells[j] for j in left), sources + added
                    )
                    for actions in [tuple(left[j] for j in subset)]
                ),
                default=(0, ()),
            )
            score += 0.68 * suffix[0]
            after = suffix[1]
        for j in (None, *take):
            if j not in by_start or by_start[j][0] < score:
                by_start[j] = (score, take, after)
    return by_start


def choose(spells, lands, active, all_mana, land_count, menu, base, depth):
    """Menu tuples contain a slot, a type and a physical card index."""
    actions = {i: (k, j) for i, k, j in menu}
    check(len(menu) == len(actions) and base in actions, "invalid legal menu")
    kind, old = actions[base]
    if kind not in ("land", "cast"):
        return
    if kind == "cast" and any(k == "land" for k, _ in actions.values()):
        return
    available = {j for k, j in actions.values() if k == kind}
    if len(available) < 2:
        return
    if kind == "land":
        scores = {
            j: schedule(spells, lands, active, all_mana, land_count, j, depth)[None]
            for j in sorted(available)
        }
    else:
        result = schedule(spells, lands, active, all_mana, land_count, None, depth)
        if old not in result:
            return  # alternate costs and discounts
        scores = {
            j: result[j]
            for j in available
            if j in result
            and (spells[j].category in ("body", "engine", "dig") or j == old)
        }
    ranked = [
        (scores[j][0], i, j)
        for i, (k, j) in actions.items()
        if k == kind and j in scores
    ]
    value, choice, best = max(ranked, key=lambda q: q[0])
    gap = value - scores[old][0]
    if gap < 0.20:
        return

    def trace(j):
        v, a, b = scores[j]
        return dict(
            value=v, now=[spells[i].name for i in a], next=[spells[i].name for i in b]
        )

    cards = lands if kind == "land" else spells
    return dict(
        choice=choice,
        reason=kind,
        old=cards[old].name,
        new=cards[best].name,
        gap=gap,
        teacher=trace(old),
        policy=trace(best),
    )


def decide(row, depth):
    r = public(row)
    check(depth in PLANS, "unknown planner")
    if r["ask"] != "Priority" or r["turn"] > LIMIT:
        return
    raw = bytes.fromhex(r["x"])
    check(raw[0] == 4 and raw[5] == 0 and 0 <= r["base"] < raw[4], "bad menu")
    d = unpack([raw])
    cats, num, kind, card_ids, ptr = (
        d[k][0] for k in ("cats", "nums", "kind", "card", "ptrs")
    )
    check(num[1:3, 18].argmax() == r["actor"], "wrong seat")
    if ((kind == 3) & (cats[:, 0] == STACK)).any():
        return
    phase = int(cats[0, 3])
    our = bool(num[1:3, 18] @ num[1:3, 19])
    current = raw[3] + r["base"]
    if cats[current, 8] not in (1, CAST):
        return
    vocab = catalog()
    at = lambda j: vocab[int(card_ids[j])]
    spells = []
    lands = []
    active = []
    sources = []
    idx = {}
    land_count = 0
    fighting = False
    for i in np.flatnonzero(kind == 3):
        item = at(i)
        if cats[i, 0] == 2 and cats[i, 1] == 1:
            if item.colors:
                idx[i] = ("land", len(lands))
                lands.append(item)
            elif item.value:
                idx[i] = ("cast", len(spells))
                spells.append(item)
        elif cats[i, 0] == BATTLE and cats[i, 2] == 1:
            colors = None
            if num[i, 8] > 0:
                land_count += 1
                colors = item.colors or frozenset("C")
            elif item.accelerates:
                colors = item.accelerates
            if colors:
                sources.append(colors)
                if not num[i, 76] and not (num[i, 5] > 0 and num[i, 77]):
                    active.append(colors)
            fighting |= bool(num[i, 80] or num[i, 82])
    if not spells or len(spells) > 9 or len(lands) > 7:
        return
    menu = []
    hold = None
    for i in range(raw[4]):
        a = raw[3] + i
        if cats[a, 7] == PASS:
            hold = i
        j = int(ptr[a, 0])
        if j not in idx:
            continue
        k, x = idx[j]
        if cats[a, 8] == (1 if k == "land" else CAST):
            menu.append((i, k, x))
    if not any(i == r["base"] for i, _, _ in menu):
        return
    if our and phase in (4, 10):
        better = choose(
            spells,
            lands,
            tuple(active),
            tuple(sources),
            land_count,
            menu,
            r["base"],
            depth,
        )
        if better:
            return better
    # Save combat tricks through repeated empty priority windows, including
    # the opponent's upkeep. Let v115 respond to the stack or a live combat.
    if hold is not None and cats[current, 8] == CAST and not fighting:
        c = at(ptr[current, 0])
        if c.category in ("protect", "pump") and phase not in (6, 7):
            if our and phase == 4 and "main phase" in cards_text(c.name):
                return
            return dict(choice=hold, reason="save", old=c.name, new="Pass")
    return None


@lru_cache(maxsize=1)
def texts():
    return json.loads(Path("texts.json").read_text())


def cards_text(name):
    return texts().get(name, "").lower()
