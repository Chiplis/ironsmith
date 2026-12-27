"""Discard replacements, priority, and cycling as a hand activation."""

_MADNESS = {
    "A card with madness that's discarded counts as having been discarded": "discard_cost",
    "A spell cast for its madness cost is put onto the stack like any other spell.": "counter",
    "Cards are discarded in a Magic game only from a player's hand.": "mill",
    "If you choose not to cast a card with madness when the madness triggered ability resolves,": "decline",
    "If you discard a card with madness to pay the cost of a spell or activated ability,": "priority",
    "If you discard a card with madness while a spell or ability is resolving,": "during",
    "Madness works independently of why you're discarding the card.": "routes",
    "Casting a spell with madness ignores the timing rules based on the card's card type.": "timing",
}

# Focus actual casting on ordinary mana costs with legal targets in the fixture.
_SPECIAL = {"Broken Concentration", "Circular Logic", "Emrakul, the World Anew",
            "Violent Eruption", "Avacyn's Judgment", "From Under the Floorboards",
            "Welcome to the Fold", "Call to the Netherworld", "Frantic Purification"}


def select(row, card):
    text = row["comment"].replace("’", "'").replace("“", '"').replace("”", '"')
    face = (card.get("card_faces") or [card])[0]
    oracle = face.get("oracle_text", "")
    if any(line.startswith("Madness ") for line in oracle.splitlines()):
        for prefix, key in _MADNESS.items():
            if text.startswith(prefix):
                if key in ("counter", "timing") and (
                    face["name"] in _SPECIAL or "Aura" in face["type_line"]
                ):
                    return None
                if key == "timing" and "Instant" in face["type_line"]:
                    return None
                return key

    if text.startswith(('An ability that triggers whenever you "cycle or discard" a card triggers only once',
                        "Some cards have an ability that triggers whenever you cycle any card.")):
        if "whenever you discard a card" in oracle.lower() or "whenever you cycle" in oracle.lower():
            return "observe"
    if not any("cycling " in line.lower().split(" (")[0] for line in oracle.splitlines()):
        return None
    if text.startswith(("Cycling is an activated ability.", "Basic landcycling is an activated ability.")):
        return "activated"
    if text.startswith(("Typecycling is a form of cycling.", "Basic landcycling is a form of cycling.",
                        "Landcycling is a form of cycling.")):
        return "type"
    if "when you cycle" not in oracle.lower():
        return None
    if text.startswith(("When you cycle this card, first the cycling ability goes on the stack,",
                        "If you cycle this card, the cycling ability goes on the stack,",
                        "Triggered abilities from cycling a card and the cycling ability itself aren't spells.",
                        "Some cards with cycling have an ability that triggers when you cycle them,")):
        return "ordered"
    if text.startswith("The cycling ability and the triggered ability are separate."):
        return "independent"
    if text.startswith(("You can cycle this card even if there are no targets for the triggered ability.",
                        "You can cycle a card even if it has a triggered ability from cycling that won't have a legal target.")):
        if "target creature" in oracle.lower() and "any target" not in oracle.lower():
            return "no_creature"
    return None
