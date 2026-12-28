"""Earthbend, land-play limits and land type / entry rules."""


def select(row, card):
    text = row["comment"].lower().replace("’", "'").replace("“", '"').replace("”", '"')
    name = row["card"]
    front = (card.get("card_faces") or [card])[0]
    oracle = front.get("oracle_text", "").lower()
    typ = front.get("type_line", "")
    for prefix, mode in (
        ('"earthbend n" means "target land you control becomes a 0/0', "earth"),
        ("if a land was animated by earthbend and would go to any zone other", "other"),
        ("you may target a land that is already a creature, perhaps because of a previous earthbend", "again"),
    ):
        if text.startswith(prefix):
            return ("" if name == "Earthbending Lesson" else "shared:") + mode
    if name == "Druid Class" and text.startswith("if you have more than one druid class at level 2"):
        return "druid"
    if name == "Cactarantula" and "multiple deserts" in text:
        return "desert-cost"
    if text.startswith(("if an ability checks whether you control a desert or there is a desert card",
                        "for abilities that trigger only if you control a desert or there is a desert card")):
        if name in ("Solitary Camel", "Sidewinder Naga", "Desert's Hold", "Unquenchable Thirst", "Sand Strangler", "Wretched Camel", "Gilded Cerodon", "Wall of Forgotten Pharaohs"):
            return "desert"
    if text.startswith('because you never "cast" a land card,') and ("land creature" in text or "artifact land" in text):
        return "arbor"
    if "Land" in typ:
        if "Planet" in typ and text.startswith("planet is a land subtype with no special meaning."):
            return "planet"
        if text.startswith('the "snarl" itself doesn\'t have any land subtypes.'):
            return "snarl"
        if text.startswith("if you began the game with two or more opponents but now only have one"):
            return "opponents"
        if text.startswith(("if one of these lands enters", "if this land enters")) and (
            "at the same time as" in text or "zero, one, or two other lands" in text):
            for clause, key in (
                ("unless you control two or fewer other lands", "fast"),
                ("unless you control two or more other lands", "slow"),
                ("unless you control two or more basic lands", "basic-two"),
                ("unless you control a basic land", "basic-one"),
            ):
                if clause in oracle:
                    return key
        if text.startswith("however, because these cards have basic land types, effects that specify"):
            return "dual"
        if name.startswith("Castle ") and text.startswith("although the common lands have basic land types"):
            return "castle"
    if ("doesn't count as playing a land" in text or "isn't the same as playing a land" in text) and "land" in text:
        return "put" if name == "Growth Spiral" else "shared:put"
    if "land" in text and ("exile" in text or "exile" in oracle) and any(phrase in text for phrase in (
        "only if you haven't played a land", "only if you have any available land plays",
        "can't play it unless you have land plays available", "if it's a land, you can't play it unless",
        "if one is a land, you can't play it unless", "you cannot play a land exiled this way if you have already played",
        "you may only play a land from exile this way during your",
    )):
        return "shared:exiled"
    return None
