"""Adventure and Omen clauses. The mana-value family owns explicit MV checks."""


def select(row, card):
    if card["layout"] != "adventure" or len(card.get("card_faces", [])) != 2:
        return None
    front, spell = card["card_faces"]
    omen = "Omen" in spell["type_line"]
    if not omen and "Adventure" not in spell["type_line"]:
        return None
    text = row["comment"].replace("’", "'")
    if text.startswith("If an effect instructs you to choose a card name, you may choose the alternative"):
        return "name"
    # Twice Upon a Time's front is itself a sorcery with a Doctors restriction.
    if "Sorcery" in front["type_line"]:
        return None
    if text.startswith("If an adventurer card ends up in exile for any other reason"):
        return "unrelated_exile"
    if text.startswith(("You must still follow any timing restrictions and permissions for the permanent spell",
                        "You must still follow any timing restrictions and permissions for the card you play from exile",
                        "You must still follow any relevant timing rules for the permanent spell")):
        return "flash" if "Flash" in front["oracle_text"].splitlines() else "timing"
    if text.startswith("An effect may refer to a card, spell, or permanent that"):
        return "has_adventure"
    if text.startswith("If an object becomes a copy of an object that has an Adventure"):
        return "token"
    if text.startswith("If an Omen spell is countered"):
        return "countered"
    if text.startswith("If a spell is cast as an Adventure, its controller exiles it"):
        return "departures"
    # The free-cast board includes creatures, artifacts and graveyard cards,
    # but no combat, pending abilities, competing spells or divided allocations.
    if any(term in spell["oracle_text"] for term in (
        "target spell", "target noncreature spell", "target activated", "target attacking",
        "divided as", "Distribute", "additional cost to cast", "with flying.",
    )):
        return None
    if text.startswith(("Casting a card as an Adventure isn't casting it for an alternative cost",
                        "Casting a card as an Omen isn't casting it for an alternative cost")):
        return "free"
    if text.startswith(("If you cast an adventurer card as an Adventure, use only its alternative characteristics",
                        "If you cast an omen card as an Omen, use only its alternative characteristics")):
        return "permission"
    if text.startswith("If an effect copies an Adventure spell, that copy is exiled"):
        return "copy"
    if text.startswith("If an Omen spell is copied, that copy is also an Omen"):
        return "omen_copy"
    if text.startswith("If a spell is cast as an Omen, its controller shuffles it"):
        return "omen_resolve"
    return None
