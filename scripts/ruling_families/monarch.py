"""Monarch designation and attack-trigger families."""
import re


def select(row, card):
    r = row["comment"].lower().replace("’", "'").replace("“", '"').replace("”", '"')
    if "monarch" in r:
        for prefix, case in (
            ("the game starts with no monarch.", "initial"),
            ("if the monarch leaves the game during", "leave"),
            ("if combat damage dealt to the monarch causes", "lethal"),
            ("if the triggered ability that causes the monarch to draw", "draw"),
            ("there are two inherent triggered abilities associated with being the monarch.", "both"),
            ("being the monarch carries two inherent triggered abilities.", "both"),
            ('abilities that trigger whenever you "become the monarch" trigger only', "repeat"),
        ):
            if r.startswith(prefix):
                return "shared:monarch:" + case
    if r.startswith("raid abilities evaluate the entire turn"):
        return "shared:raid:history"
    if r.startswith("raid abilities care only that you attacked"):
        return "shared:raid:defenders"
    if r.startswith("some raid abilities trigger at the beginning of your end step"):
        return "raid:end"
    face = (card.get("card_faces") or [card])[0]
    oracle = face.get("oracle_text", "").lower().replace("’", "'")
    if re.search(r"^(?:[\w ,;-]+[,;] )?exalted\b", oracle, re.M):
        for prefix, case in (
            ("exalted abilities will resolve before blockers", "before"),
            ("exalted bonuses last until end of turn", "twice"),
            ("if you attack with multiple creatures, but then", "many"),
            ("if you declare exactly one creature as an attacker", "one"),
            ("some effects put creatures onto the battlefield attacking", "late"),
        ):
            if r.startswith(prefix):
                return "exalted:" + case
    if "Creature" not in face.get("type_line", ""):
        return None
    if "battalion" in oracle and r.startswith("the three attacking creatures don't have to"):
        return "battalion"
    if re.search(r"^training\b", oracle, re.M):
        if r.startswith("a creature's training ability triggers only"):
            return "training:late"
        if r.startswith("once a creature's training ability has triggered"):
            return "training:gone"
    if "attacks and isn't blocked" in oracle and r.startswith('an ability that triggers when something "attacks and isn\'t blocked"'):
        return "unblocked"
    return None
