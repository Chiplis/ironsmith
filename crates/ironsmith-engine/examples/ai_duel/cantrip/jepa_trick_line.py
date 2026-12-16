"""Carry a combat trick across priority windows instead of asking for only one pass."""

from functools import lru_cache
from pathlib import Path
import json, re
import numpy as np
from jepa_distance import public
from jepa_frontier import check
from jepa_features import unpack, CAST, PASS, BATTLE, STACK
from jepa_worlds import fingerprint


@lru_cache(maxsize=1)
def cards():
    text = json.loads(Path("texts.json").read_text())
    return [""] + [
        text.get(n, "").lower() for n in json.loads(Path("names.json").read_text())
    ]


@lru_cache(maxsize=4096)
def purpose(text):
    """Exclude modal spells, cantrips, opposing debuffs, removal and group effects."""
    if not (
        "type: instant" in text
        and ("target creature" in text or "target permanent" in text)
        and ("until end of turn" in text or "this turn" in text)
    ):
        return ""
    if any(
        x in text
        for x in (
            "choose one",
            "up to one target",
            "target opponent",
            "draw a card",
            "gets -",
            "destroy target",
            "exile target",
            "gains haste",
            "creatures you control get",
        )
    ):
        return ""
    if any(
        x in text
        for x in (
            "hexproof",
            "protection from",
            "indestructible",
            "can't be the target",
            "when this creature dies",
            "undying",
        )
    ):
        return "guard"
    if re.search(r"gets \+[1-9x]\d*/\+(?:\d+|x)", text):
        return "main" if "during your main phase" in text else "power"
    return ""


def reserve(kind, phase, own, enemy_stack, ready, combat, lands, threats, passed):
    """A visible adverse stack, active combat or a main-phase bonus can justify spending now."""
    if not kind or enemy_stack or passed is None or (phase in (6, 7) and combat):
        return None
    main = own and phase in (4, 10)
    if main and lands:
        return lands[0], "land"
    if kind == "main" and own and phase == 4 and ready:
        return None
    if main and threats:
        return max(threats, key=lambda item: item[1])[0], "deploy"
    return passed, "reserve"


def choose(row, armed=False):
    """No decision uses the identity, private view or prompts of the other seat."""
    r = public(row)
    if r["ask"] not in (
        ("Priority", "ChooseTarget", "DeclareAttackers") if armed else ("Priority",)
    ):
        return None
    raw = bytes.fromhex(r["x"])
    off, n = raw[3:5]
    base = r["base"]
    check(raw[0] == 4 and not raw[5] and 0 <= base < n, "invalid visible options")
    d = unpack([raw])
    kinds, c, v, p, ids = [d[k][0] for k in ("kind", "cats", "nums", "ptrs", "card")]
    check(int(v[1:3, 18].argmax()) == r["actor"], "other perspective")
    profile = cards()

    def text(j):
        return profile[int(ids[j])] if j != 255 else ""

    def ref(i):
        return int(p[off + i, 0])

    def trick(i):
        return purpose(text(ref(i)))

    def cast(i):
        return c[off + i, 8] == CAST and ref(i) != 255

    def passed(i):
        return c[off + i, 7] == PASS

    def infect(j):
        return bool(re.search(r"\binfect\b", text(j)))

    if r["ask"] == "Priority" and not (
        (cast(base) and trick(base)) or (armed and passed(base))
    ):
        return None
    field = (kinds == 3) & (c[:, 0] == BATTLE) & (v[:, 5] > 0)
    ours = np.flatnonzero(field & (c[:, 2] == 1))
    stack = np.flatnonzero((kinds == 3) & (c[:, 0] == STACK))
    opposed = any(c[j, 2] == 2 for j in stack)
    own = bool(v[1:3, 18] @ v[1:3, 19])
    phase = int(c[0, 3])
    ready = [j for j in ours if not v[j, 76] and not v[j, 77]]
    combat = [j for j in ours if v[j, 80] or v[j, 82]]
    through = [j for j in combat if v[j, 80] and not v[j, 81]]
    if r["ask"] == "ChooseTarget":
        kind = purpose(text(int(p[0, 3])))
        if kind not in ("power", "main") or opposed:
            return None
        choices = [i for i in range(n) if ref(i) in ours]
        if not choices:
            return None

        def value(i):
            j = ref(i)
            return j in through, j in combat, j in ready, infect(j), i == base

        best = max(choices, key=value)
        if best != base and (ref(best) in combat or ref(best) in ready):
            return best, "focus", kind
        return None
    if r["ask"] == "DeclareAttackers":
        if (
            n == 2
            and own
            and ref(base) in ready
            and infect(ref(base))
            and ref(1 - base) == ref(base)
            and p[off + base, 1] == 255
            and p[off + 1 - base, 1] != 255
        ):
            return 1 - base, "attack", "infect"
        return None
    passes = [i for i in range(n) if passed(i)]
    if len(passes) != 1 or opposed or len(stack):
        return None
    if cast(base):
        kind = trick(base)
        land = [i for i in range(n) if c[off + i, 8] == 1]
        bodies = [
            (i, (infect(ref(i)), float(v[ref(i), 3]), -i))
            for i in range(n)
            if cast(i)
            and re.search(r"type: [^\n]*creature", text(ref(i)))
            and not purpose(text(ref(i)))
        ]
        move = reserve(
            kind,
            phase,
            own,
            opposed,
            bool(ready),
            bool(combat),
            land,
            bodies,
            passes[0],
        )
        if move is not None:
            i, why = move
            check(i != base and 0 <= i < n, "not an alternative")
            return i, why, kind
    if armed and passed(base) and own and phase == 7 and through:
        for i in range(n):
            if cast(i) and trick(i) in ("power", "main"):
                return i, "boost", trick(i)
    return None


def event(row, index, proposal):
    choice, rule, kind = proposal
    return dict(
        index=index,
        turn=row["turn"],
        seat=row["actor"],
        ask=row["ask"],
        base=row["base"],
        choice=choice,
        rule=rule,
        kind=kind,
        observation=fingerprint(row),
    )


def first(rows, seat):
    for j, r in enumerate(rows):
        if r["actor"] == seat:
            proposed = choose(r)
            if proposed:
                return event(r, j, proposed)
    return None
