"""Select mana-value clauses. Derive expectations from the printed Scryfall
costs independently of the runtime's parser, including repeated X symbols.
"""

import re


def _cost(face):
    fixed = xs = 0
    for symbol in re.findall(r"\{([^{}]+)\}", face["mana_cost"]):
        if symbol == "X":
            xs += 1
        elif symbol.isdecimal():
            fixed += int(symbol)
        elif re.fullmatch(r"(?:2/)?[WUBRGCS](?:/[WUBRGP])*", symbol):
            fixed += 2 if symbol.startswith("2/") else 1
        else:
            raise ValueError(f"Unexpected mana symbol {symbol!r}")
    return f"{fixed}:{xs}"


def select(row, card):
    text = row["comment"].strip().replace("’", "'")
    if "mana value" not in text:
        return None
    layout = card["layout"]
    faces = card.get("card_faces", [])
    if len(faces) == 2:
        family = None
        if layout == "split":
            if text.startswith("To cast a fused split spell, pay both"):
                family = "fuse"
            elif text.startswith("While on the battlefield, a Room's characteristics"):
                family = "room"
            elif text.startswith((
                "A split card's characteristics are a combination",
                "While not on the stack, the characteristics of a split card",
                "While in any zone other than the stack or the battlefield, a Room card",
                "On the stack, a split spell that hasn't been fused",
                "If an effect allows you to cast a spell with certain characteristics, consider only the characteristics of the half",
                "If an effect allows you to cast a spell with certain characteristics, consider only the characteristics of the door",
            )):
                family = "split"
        elif layout == "modal_dfc" and text.startswith("The mana value of a modal double-faced card is based"):
            family = "modal"
        elif layout == "transform" and text.startswith((
            "The mana value of a transforming double-faced card is the mana value of its front",
            "The mana value of a nonmodal double-faced card is the mana value of its front",
            "The mana value of a converted permanent on the battlefield is equal",
            "The mana value of a double-faced card not on the battlefield",
            "The back face of a double-faced card doesn't have a mana cost.",
        )):
            family = "transform"
        elif layout == "prepare" and text.startswith("A preparation card is a creature card in every zone."):
            family = "prepare"
        elif layout == "adventure" and text.startswith((
            "An adventurer card is a permanent card in every zone",
            "This adventurer card is a permanent card in every zone",
            "An adventurer card uses only its non-Adventure characteristics",
            "An omen card is a creature card in every zone",
            "When casting a spell as an Adventure, use the alternative characteristics",
            "When playing a card as an Adventure, use the alternative characteristics",
            "When casting a spell as an Omen, use the alternative characteristics",
            "In every zone other than the stack, Twice Upon a Time uses only",
        )):
            family = "adventure"
        if family:
            return f"{family}:{_cost(faces[0])}:{_cost(faces[1])}"

    # These clauses are about the object inspected by the ruling's card.
    if "{X}" in text and "without paying" not in text:
        if re.search(r"\bX is (?:considered to be )?0 (?:for the purpose of |when )(?:determining|calculating)", text):
            return "x-noncreature" if "instant or sorcery" in text else "x-zero"
        if text.startswith(("If a spell ", "For spells ", "If the spell ", "If the target spell ", "If the creature spell ", "If the noncreature spell ")) and re.search(r"(?:use|include) the value chosen for (?:that )?X", text):
            return "x-noncreature" if "noncreature" in text else "x-spell"

    if layout != "normal" or "Land" in card["type_line"]:
        return None
    if text.startswith((
        "A spell's mana value is determined only by its mana cost. Ignore any alternative costs",
        "The mana value of a spell with spree is determined only by its mana cost",
        "The mana value of a spell with tiered is determined only by its mana cost",
        "Additional costs don't affect a spell's mana value.",
        "The mana cost and mana value of strive spells don't change",
    )):
        return "increase:" + _cost(card)
    if text.startswith("The mana value of a spell cast without paying its mana cost is determined") and "{X}" not in card["mana_cost"]:
        return "free:" + _cost(card)
    if text.startswith(("Delve doesn't change a spell's mana cost or mana value.", "Improvise doesn't change a spell's mana cost or mana value.")):
        return "reduced:" + _cost(card)
    if text.startswith("To calculate the mana value of a card with Phyrexian mana symbols") and "/P}" in card["mana_cost"]:
        return "phyrexian:" + _cost(card)
    return None
