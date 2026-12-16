"""Estimate whether an optional life payment creates a main-phase play."""

from itertools import combinations
import re
import numpy as np
from jepa_curve import cost, land, mana
from jepa_develop import payable
from jepa_features import BATTLE, STACK, unpack
from jepa_frontier import check
from jepa_hand_context import HAND


def shock(text):
    return land(text) and "you may pay 2 life. If you don't, it enters tapped." in text


def spell(text):
    pips = cost(text)
    if (
        land(text)
        or not pips
        or not all(re.fullmatch(r"\d+|[WUBRGC](?:/[WUBRG])?", s) for s in pips)
    ):
        return None
    return pips, sum(int(s) if s.isdigit() else 1 for s in pips)


def proactive(text):
    return any(
        line.startswith("Type:")
        and any(
            t in line
            for t in ("Artifact", "Enchantment", "Creature", "Planeswalker", "Battle")
        )
        for line in text.splitlines()
    )


def opportunity(hand, sources, extra):
    """Compare the best one- and two-spell sequences with and without the land."""
    plans = [(i, spell(t), proactive(t)) for i, t in enumerate(hand)]
    plans = [(i, p, v, k) for i, c, k in plans if c for p, v in [c] if v > 0]
    ready, paid = 0, 0
    unlocked = []
    for size in (1, 2):
        for group in combinations(plans, size):
            pips = tuple(p for item in group for p in item[1])
            value = sum(item[2] for item in group)
            if not payable(pips, [*sources, extra]):
                continue
            available = payable(pips, sources)
            if size == 1 and not available:
                unlocked.append(group[0][0])
            if all(item[3] for item in group):
                if available:
                    ready = max(ready, value)
                paid = max(paid, value)
    return dict(ready=ready, paid=paid, unlocked=unlocked)


def choose(info):
    return int(
        info["life"] >= 7
        and info["main"]
        and not info["stack"]
        and info["paid"] > info["ready"]
    )


def evaluate(raw, seat, texts):
    """A single legal menu and the seat's observation are sufficient."""
    check(
        seat in (0, 1) and raw[0] == 4 and not raw[5] and raw[3] + raw[4] == raw[2],
        "invalid observation",
    )
    if raw[4] != 2:
        return None
    d = unpack([raw])
    k, c, v, p, ids = (d[t][0] for t in ("kind", "cats", "nums", "ptrs", "card"))
    # Game pointer 3 identifies the source. Require both No and Yes in that order.
    j = int(p[0, 3])
    if c[0, 4] != 10 or j == 255 or k[j] != 3 or not shock(texts[ids[j]]):
        return None
    check(
        list(c[raw[3] : raw[2], 7]) == [14, 13] and raw[6] == 3,
        "unexpected optional payment",
    )
    check(v[1 + seat, 18] == 1 and v[2 - seat, 18] == 0, "other player's perspective")
    me = v[1 + seat]
    sources = [
        frozenset(symbol)
        for symbol, count in zip("WUBRGC", me[6:12], strict=True)
        for _ in range(min(20, int(round(float(count) * 8))))
    ]
    board = (k == 3) & (c[:, 0] == BATTLE) & (c[:, 2] == 1) & (v[:, 76] == 0)
    for i in np.flatnonzero(board):
        if i == j or (v[i, 5] and v[i, 77]):
            continue
        text = texts[ids[i]]
        if land(text) or ("Add " in text and "{T}" in text):
            sources.append(mana(text))
    hand = [
        int(ids[i])
        for i in np.flatnonzero((k == 3) & (c[:, 0] == HAND) & (c[:, 1] == 1))
        if i != j
    ]
    items = opportunity([texts[i] for i in hand], sources, mana(texts[ids[j]]))
    items["unlocked"] = [hand[q] for q in items["unlocked"]]
    info = dict(
        card=int(ids[j]),
        life=int(round(float(me[0]) * 16)),
        main=bool(me[19] and c[0, 3] in (4, 10)),
        stack=bool(((k == 3) & (c[:, 0] == STACK)).any()),
        sources=len(sources),
        **items
    )
    return dict(**info, choice=choose(info))
