"""Graveyard permissions, prices, and stack exits. Shared cases explicitly
exercise a real representative when a ruling is attached to a grant source."""

import re
from . import flashback

_NUMBERS = "zero one two three four five six seven eight nine ten".split()
_ESCAPE = {
    "if a card has multiple abilities giving you permission to cast it, such as two escape": "choices",
    "once you begin casting a spell with escape,": "announce",
    "escape's permission doesn't change when": "timing",
    "if you cast a spell with its escape permission,": "extra",
    "if a card with escape is put into your graveyard during your turn,": "priority",
    "after an escaped spell resolves,": "resolve",
    "after an escaped permanent spell resolves,": "resolve",
}


def pips(cost):
    return "".join("C" * int(x) if x.isdigit() else x[0]
                   for x in re.findall(r"\{([^}]+)\}", cost))


def select(row, card):
    text = row["comment"].strip().translate(str.maketrans("’“”", "'\"\""))
    t = text.lower()
    face = (card.get("card_faces") or [card])[0]
    oracle = face.get("oracle_text", "")
    name = face["name"]
    kind = "i" if "Instant" in face["type_line"] else "s"
    if "flashback" in t and text in flashback._RULES:
        if flashback.select(row, card):
            return None
        rule = flashback._RULES[text]
        life = re.search(r"^Flashback—((?:\{[WUBRG0-9]+\})+), Pay 3 life", oracle, re.M)
        if life and name != "Spirit Flare":
            return f"life:{rule}:{kind}:{pips(life[1])}"
        # Use the named card for a simple sacrifice or tap flashback price.
        if name in ("Cabal Therapy", "Battle Screech", "Dread Return", "Group Project", "Lava Dart"):
            return f"nonmana:{rule}:{kind}:"
        # Spirit Flare and Burning Oil need combat targets. Preserve instant
        # timing for the representative instead of manufacturing combat.
        if kind == "i":
            return f"shared:flash:{rule}:i:CCU"
        return f"shared:flash:{rule}:s:CCR"
    if "escape" in t:
        for prefix, rule in _ESCAPE.items():
            if not t.startswith(prefix):
                continue
            m = re.search(r"^Escape—((?:\{[WUBRG0-9]+\})+), Exile (\w+) other cards from your graveyard", oracle, re.M)
            if not m or m[2] not in _NUMBERS or name == "Cling to Dust":
                return f"shared:escape:{rule}:s:CCCCB:3"
            return f"escape:{rule}:{kind}:{pips(m[1])}:{_NUMBERS.index(m[2])}"
    if "retrace" in t and re.search("^Retrace", oracle, re.M):
        if t.startswith("casting a card by using its retrace ability"):
            rule = "pay"
        elif "follows the normal timing rules" in t:
            rule = "timing"
        elif t.startswith("if the active player casts a spell that has retrace"):
            if name in ("Decaying Time Loop", "Glamerdye", "Embrace the Unknown"):
                return None
            rule = "again"
        elif "countered" in t and "you may use the retrace ability" in t:
            rule = "retry"
        else:
            return None
        return f"retrace:{rule}:{kind}:{pips(face['mana_cost'])}"
    if "jump-start" in t:
        if t.startswith("a spell cast using jump-start will always be exiled"):
            rule = "exit"
        elif t.startswith("if a card with jump-start is put into your graveyard"):
            rule = "priority"
        elif "timing restrictions and permissions" in t:
            rule = "timing"
        else:
            return None
        if not re.search("^Jump-start", oracle, re.M):
            return f"shared:jump:{rule}:i:CU"
        return f"jump:{rule}:{kind}:{pips(face['mana_cost'])}"
    if "disturb" in t and card.get("card_faces"):
        m = re.search(r"^Disturb ((?:\{[WUBRG0-9]+\})+)", oracle, re.M)
        if m and t.startswith(('"disturb [cost]" means', "the back face of each card with disturb",
                              "when you cast a spell using a card's disturb ability",
                              "to determine the total cost of a spell, start with the mana cost or alternative cost (such as a disturb cost)")):
            return f"disturb:face:s:{pips(m[1])}"
    if "aftermath" in t and card.get("card_faces"):
        back = card["card_faces"][1]
        if not re.search("^Aftermath", back.get("oracle_text", ""), re.M):
            return None
        if t.startswith("if another effect allows you to cast a split card with aftermath from any zone"):
            if name in ("Failure", "Reduce", "Refuse", "Commit", "Farm", "Heaven"):
                return None
            return "aftermath:exile:s:"
        if t.startswith(("once you've started to cast a spell with aftermath from your graveyard,",
                         "a spell with aftermath cast from a graveyard will always be exiled")):
            if name in ("Cut", "Heaven", "Refuse", "Failure", "Start"):
                return None
            return f"aftermath:stack:s:{pips(back['mana_cost'])}"
    return None
