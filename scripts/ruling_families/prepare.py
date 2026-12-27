"""CR 722. Exercise actual linked creature and prepare-spell definitions."""

_PREFIXES = {
    "A creature with a prepare spell can't become prepared more than once": "repeat",
    "A creature without a prepare spell can't become prepared.": "absent",
    "As an effect causes a creature with a prepare spell to become prepared": "cast",
    "Being prepared isn't a copiable value.": "copy",
    "Casting a copy of a prepare spell from exile isn't casting it for an alternative cost.": "free",
    "Creating a copy of a creature's prepare spell in exile ignores copy exceptions": "exceptions",
    "If a prepared creature loses all abilities,": "abilities",
    "If a prepared creature stops being a creature,": "change",
    "If an effect causes a creature to become unprepared,": "unprepare",
    "If an effect instructs you to choose a card name, you may choose the alternative prepare spell's name.": "name",
    "Only the current controller of a prepared creature can cast": "control",
    "Preparation cards can only be cast with their base characteristics.": "base",
    "Preparation cards can be cast only with their base characteristics.": "base",
    "While copies of spells in zones other than the stack cease to exist when state-based actions are checked, this does not apply to copies of prepare spells": "sba",
}


def select(row, card):
    if card.get("layout") != "prepare" or len(card.get("card_faces", [])) != 2:
        return None
    text = row["comment"].replace("’", "'")
    for prefix, scenario in _PREFIXES.items():
        if text.startswith(prefix):
            return scenario
    if text.startswith("If a prepare spell with one or more targets has no legal targets"):
        # Use object targets that can actually leave their zone. Player-only
        # and untargeted insets need a different interaction.
        spell = card["card_faces"][1]["oracle_text"].lower()
        if "target" in spell and not any(
            phrase in spell for phrase in ("target player", "target opponent", "any target")
        ):
            return "fizzle"
    return None
