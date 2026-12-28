"""Death, return, and delayed exile rulings."""

import re


def select(row, card):
    t = row["comment"].lower().replace("’", "'")
    if not any(k in t for k in ("persist", "undying", "unearth", "afterlife")):
        return None
    oracle = (card.get("card_faces") or [card])[0].get("oracle_text", "")
    if "unearth" in t:
        rule = None
        if t.startswith("activating a") and "unearth ability isn't the same as casting" in t:
            rule = "activation"
        elif t.startswith("if you activate a card's unearth ability but that card is removed"):
            rule = "removed"
        elif t.startswith("unearth grants haste to the") and "neither" in t:
            rule = "haste"
        elif t.startswith("at the beginning of the") and "returned to the battlefield with unearth is exiled" in t:
            rule = "delayed"
        elif t.startswith(("if a creature returned to the battlefield", "if a permanent returned to the battlefield")) and "unearth" in t and "would leave" in t:
            rule = "replacement"
        if rule:
            price = re.search(r"^Unearth ((?:\{[0-9WUBRG]+\})+)(?: |$)", oracle, re.M)
            if not price:
                return f"shared:unearth:{rule}:B"
            mana = "".join("C" * int(pip) if pip.isdigit() else pip[0]
                           for pip in re.findall(r"\{(.*?)\}", price[1]))
            return f"unearth:{rule}:{mana}"
    if t.startswith("because blockers are chosen all at once, you can't block with a creature with afterlife"):
        m = re.search(r"^Afterlife (\d+)", oracle, re.M)
        return "afterlife:" + m[1] if m else "shared:afterlife:1"
    for start, rule in (
        ("if a creature with persist stops being a creature", "artifact"),
        ("if a creature with persist that has +1/+1 counters", "lethal"),
        ("if a creature with undying that has +1/+1 counters", "lethal"),
        ("if a permanent has multiple instances of persist", "multiple"),
        ("if a creature has multiple instances of persist", "multiple"),
        ("if a creature has multiple instances of undying", "multiple"),
        ("if a token with no -1/-1 counters on it has persist", "token"),
        ("if multiple creatures with persist are put into the graveyard", "order"),
        ("the persist ability triggers when the permanent", "counter"),
        ("when a permanent with persist returns to the battlefield", "identity"),
        ("once persist returns the creature", "identity"),
        ("once undying returns the creature", "identity"),
        ("if a card with persist is removed from the graveyard", "removed"),
        ("if a card leaves the graveyard after it dies but before the undying trigger", "removed"),
        ("if a creature has +1/+1 counters and -1/-1 counters on it, state-based actions", "cancel"),
        ("when relentless skaabs returns to the battlefield because of its undying ability", "skaabs"),
    ):
        if t.startswith(start):
            keyword = "undying" if "undying" in t else "persist"
            shared = not re.search(r"^" + keyword + r"\b", oracle, re.I | re.M)
            return ("shared:" if shared else "") + keyword + ":" + rule
    if t.startswith(("if a non-human creature you control without a +1/+1 counter dies at the same time as mikaeus",
                     "the +1/+1 bonus that mikaeus gives")):
        return "mikaeus"
    return None
