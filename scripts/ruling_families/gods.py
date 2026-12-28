"""God transitions, evolving creatures, mentor triggers and Sliver interactions."""
import re

_GODS = {
    "counters put on a god remain": "counters",
    "if a god is attacking or blocking": "combat",
    "if a god stops being a creature": "type",
    "if an effect causes a god to lose all abilities": "lose",
    "the abilities of gods function": "abilities",
}


def select(row, card):
    r = row["comment"].replace("’", "'").lower()
    t = card.get("oracle_text", "")
    line = card.get("type_line", "")
    if "God" in line and "devotion" in t:
        for prefix, mode in _GODS.items():
            if r.startswith(prefix):
                colors = re.findall(r"\{([WUBRG])\}", card["mana_cost"])
                limit = 7 if "less than seven" in t else 5
                return f"god:{mode}:{colors[0]}:{limit - len(colors)}"
    if "evolve" in r and (re.search(r"^Evolve\b", t, re.M) or "Creature tokens you control have evolve." in t):
        mode = None
        if r.startswith("if evolve triggers,"):
            mode = "recheck"
        elif r.startswith("if multiple creatures enter") and "evolve may trigger" in r:
            mode = "multiple"
        elif r.startswith("if a creature enters") and "with +1/+1 counters" in r:
            mode = "counters"
        elif r.startswith("when comparing the stats as the evolve ability resolves,"):
            mode = "swap"
        elif r.startswith(("when comparing the stats of the two creatures for evolve",
                           "when comparing the characteristics of the two creatures for evolve",
                           "whenever a creature enters the battlefield under your control, check its power",
                           "whenever a creature you control enters check its power")):
            mode = "compare"
        if mode:
            holder = "token" if "Creature tokens you control have evolve." in t else "source"
            return f"evolve:{mode}:{holder}"
    if "mentor" in r and (re.search(r"^Mentor\b", t, re.M) or "Equipped creature gets +1/+1 and has mentor" in t):
        if r.startswith("mentor compares the power"):
            mode = "target"
        elif r.startswith("if the target creature's power is no longer less"):
            mode = "grow"
        elif r.startswith("if the creature with mentor leaves the battlefield"):
            mode = "leave"
        else:
            return None
        return f"mentor:{mode}:" + ("equipment" if "Equipment" in line else "source")
    if "Sliver" in line and "Creature" in line:
        if r.startswith("abilities that slivers grant, as well as power/toughness boosts"):
            return "sliver:stack"
        if r.startswith(("if you change the creature type of a sliver", "if the creature type of a sliver changes")):
            if card["name"] in ("Sliver Legion", "Sedge Sliver", "Ghostflame Sliver",
                               "Frenzy Sliver", "Hunter Sliver", "Virulent Sliver"):
                return "sliver:lose"
        if r.startswith("because damage remains marked") and card["name"] in ("Sliver Legion", "Sedge Sliver"):
            return "sliver:damage"
    return None
