"""Evaluate a London keep by assigning available sources to early spell costs."""

import itertools
import re

BASIC = dict(Plains="W", Island="U", Swamp="B", Mountain="R", Forest="G")
ANY = frozenset("WUBRG")
PIP = re.compile(r"\{([^}]+)\}")


def cost(text):
    if not text.startswith("Mana cost:"):
        return ()
    return tuple(PIP.findall(text.splitlines()[0]))


def land(text):
    return any("Land" in s for s in text.splitlines() if s.startswith("Type:"))


def mana(text):
    """Conservative source estimate. A fetch can find a dual in an open list."""
    colors = set()
    if re.search(
        "search your library for .*?(?:land|Plains|Island|Swamp|Mountain|Forest)",
        text,
        re.I,
    ):
        return ANY
    for line in text.splitlines():
        if line.startswith("Type:"):
            colors.update(color for kind, color in BASIC.items() if kind in line)
        if "Add " not in line:
            continue
        left, right = line.split("Add ", 1)
        if any(s not in ("T", "Q") for s in PIP.findall(left)):
            continue
        if "any color" in right or "any one color" in right:
            return ANY
        colors.update(i for i in PIP.findall(right.split(".")[0]) if i in "WUBRGC")
    return frozenset(colors or "C")


def affordable(symbols, sources):
    """Each single-mana source may pay only one pip, including for hybrids."""
    need = []
    for s in symbols:
        if s in ("X", "Y", "Z") or "/P" in s:
            continue
        if s.isdigit():
            need.extend([None] * int(s))
        else:
            need.append(set(s.split("/")))
    return len(need) <= len(sources) and any(
        all(pip is None or pip & src for pip, src in zip(need, order))
        for order in itertools.permutations(sources, len(need))
    )


def curve(hand, texts):
    if len(hand) != 7:
        raise ValueError("expected seven cards")
    cards = [texts[k] for k in hand]
    lands = [mana(t) for t in cards if land(t)]
    rocks = [
        mana(t) for t in cards if not land(t) and cost(t) == ("0",) and "Add " in t
    ]
    spells = [
        t for t in cards if not land(t) and not (cost(t) == ("0",) and "Add " in t)
    ]

    def playable(t, sources):
        if not cost(t):
            return False
        if "rather than pay" in t or "Cycling" in t or "cycling " in t:
            return True
        return affordable(cost(t), sources)

    def plays(n, bonus):
        return sum(
            any(
                playable(t, list(ls) + rocks + bonus)
                for ls in itertools.combinations(lands, min(n, len(lands)))
            )
            for t in spells
        )

    return dict(
        lands=len(lands),
        fast=len(rocks),
        now=plays(2, []),
        topdeck=plays(1, [ANY]),
        third=plays(3, []),
        spells=len(spells),
    )


def decide(info, texts):
    if set(info) != {"actor", "hand", "redraw"} or info["actor"] not in (0, 1):
        raise ValueError("invalid opening view")
    stats = curve(info["hand"], texts)
    # A no-play keep with two lands can still be functional with a draw.
    # Distinguish missing colors from delayed but already castable spells.
    stalled = (
        stats["now"] == 0
        and stats["third"] == 0
        and (stats["lands"] <= 2 or stats["topdeck"] > 0)
    )
    return dict(**info, decision=info["redraw"] or stalled, curve=stats)
