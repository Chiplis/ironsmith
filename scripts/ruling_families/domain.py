"""Domain, snow provenance, devotion timing and the intrinsic abilities of land types."""

import re

_LAND = {"Plains": "W", "Island": "U", "Swamp": "B", "Mountain": "R", "Forest": "G"}


def select(row, card):
    text = row["comment"].replace("’", "'")
    face = (card.get("card_faces") or [card])[0]
    oracle = face.get("oracle_text", "")
    typ = face.get("type_line", "")
    if text.startswith(("Domain abilities count the number of basic land types among lands you control,",
                        "The basic land types are Plains, Island, Swamp, Mountain, and Forest. Land types other than basic land types")):
        if "basic land type" in oracle:
            return "domain" if text.startswith("Domain") else "types"
    if text.startswith("Snow is a supertype, not a card type."):
        return "snow" if "Snow" in typ else "ordinary"
    if text.startswith("Snow isn't a type of mana. If an effect says you may spend mana as though it were any type,"):
        return "as-though"
    if text.startswith("The {S} symbol is a generic mana symbol. It represents a cost that can be paid by one mana that was produced by a snow source."):
        return "payment"
    if "Land" in typ:
        for subtype, prefix in (
            ("Desert", "Desert is a land subtype with no special meaning."),
            ("Town", "Town is a land type with no special meaning."),
            ("Gate", "Gate is not a basic land type."),
        ):
            if subtype in typ and text.startswith(prefix):
                return subtype
        if text.startswith(("This has basic land types, but it isn't a basic land.",
                            "This has the mana abilities associated with both of its basic land types.",
                            "Although the common lands have basic land types, they aren't basic lands.",
                            "Even though these lands have basic land types, they are not basic lands because")):
            dual = "".join(code for subtype, code in _LAND.items() if subtype in typ)
            if len(dual) == 2:
                return "dual:" + dual
    if "earthbend" in oracle.lower():
        if text.startswith("The land will retain any other types, subtypes, or supertypes it previously had."):
            return "earthbend"
        if text.startswith("Earthbend doesn't give the land you control a color."):
            return "earthcolor"
    if "devotion" in oracle.lower():
        pips = "".join(re.findall("[WUBRG]", face.get("mana_cost", "")))
        if text.startswith("If an activated ability or triggered ability has an effect that depends on your devotion to a color,"):
            return "devotion:" + pips
        if "God" in typ:
            if text.startswith("As a God enters the battlefield, your devotion to its color"):
                return "replacement:" + pips
            if text.startswith("When a God enters the battlefield, your devotion to its color"):
                return "trigger:" + pips
    return None
