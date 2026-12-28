"""Mana provenance, retention across combat steps, and immediate production."""

import re

_FIRE = {
    '"Firebending N" is a keyword that represents the ability "Whenever this creature attacks, add N {R}. Until end of combat, you don\'t lose this mana as steps end."': "quantity",
    "Firebending abilities aren't mana abilities. They use the stack and can be responded to.": "respond",
    "Mana from firebending abilities isn't lost until you leave combat and go to your second main phase. It can be used at any time during combat, even after combat damage has been dealt.": "retain",
    "Multiple instances of firebending on the same creature trigger separately, each granting you the appropriate amount of mana.": "twice",
    "Any other mana you add during combat will still be lost as normal when moving between steps of combat.": "ordinary",
}


def select(row, card):
    text = row["comment"].translate(str.maketrans("’“”", "'\"\""))
    face = (card.get("card_faces") or [card])[0]
    oracle = face.get("oracle_text", "")
    if text in _FIRE and any("firebending" in f.get("oracle_text", "").lower()
                             for f in card.get("card_faces") or [card]):
        rule = _FIRE[text]
        # Test the actual printed trigger when present. Grantors and token
        # creators use the shared keyword action on a separate creature.
        match = re.search(r"(?:^|, )firebending (\d+|X)\b", oracle, re.I | re.M)
        if match and "Creature" in face["type_line"]:
            n = match[1]
            if n == "X":
                if "where X is the number of creatures you control" in oracle:
                    n = "1"
                elif "power" in match.string[match.end():].split(".")[0]:
                    n = face["power"]
            if n.isdigit() and int(n):
                return f"fire:{rule}:{n}"
        return f"shared:fire:{rule}:2"
    if text.startswith(("Powerstone tokens are a kind of predefined token.",
                        "Powerstone tokens are a new kind of predefined token.")):
        return "shared:powerstone"
    if text.startswith("You can use the {C} added by a Powerstone token on anything that isn't a nonartifact spell."):
        return "shared:restricted"
    if "if you create a token that is a copy of a Powerstone token" in text:
        return "shared:untapped"
    if text.startswith("Sacrificing an Eldrazi Scion creature token to add {C} is a mana ability."):
        return "shared:scion"
    if text.startswith("The damage dealt to you is part of the second mana ability."):
        return "pain"
    if "commander's color identity" in oracle and "produces no mana" in text:
        if text.startswith("If you don't have a commander,"):
            return "absent"
        if text.startswith("If your commander is a card that has no colors in its color identity,"):
            return "colorless"
    return None
