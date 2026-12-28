"""Keyword actions, predefined tokens and named token replacement effects."""

_NAMED = {
    341: ("Academy Manufactor", "investigate"),
    343: ("Academy Manufactor", "manufactor1"),
    344: ("Academy Manufactor", "manufactor2"),
    2554: ("Anointed Procession", "double"),
    6286: ("Bilbo, Fellow Conspirator", "bilbo1"),
    6287: ("Bilbo, Fellow Conspirator", "bilbo2"),
    25370: ("Full Flowering", "multiple"),
    25371: ("Full Flowering", "zero"),
    48441: ("Peregrin Took", "extra"),
    69899: ("Trostani's Judgment", "exile_first"),
    76267: ("Xorn", "xorn"),
}


def select(row, card):
    if row["id"] in _NAMED:
        name, scenario = _NAMED[row["id"]]
        return scenario if row["card"] == name else None
    text = row["comment"].replace("’", "'")
    if text == "If you control no creature tokens when you populate, nothing will happen.":
        return "shared:empty"
    if text.startswith("Populate doesn't target the creature token you're copying."):
        return "shared:populate"
    if text.startswith("If two or more Roles controlled by the same player become attached to a permanent at the same time"):
        return "shared:simultaneous_roles"
    if text.startswith("Creating a Clue token this way isn't the same thing as investigating."):
        return "shared:investigate"
    if text.startswith(('Clue tokens are artifact tokens with "{2}, Sacrifice this token: Draw a card."',
                        '"Investigate" means "Create a Clue token." A Clue token is')):
        return "shared:clue"
    if text.startswith("Mutagen tokens are a kind of predefined token."):
        return "shared:mutagen"
    if text.startswith("Map tokens are a kind of predefined token."):
        return "shared:map"
    if text.startswith("A Food token is") and "You gain 3 life." in text:
        return "shared:food"
    if text.startswith("A Gold token is a colorless Gold artifact token with"):
        return "shared:gold"
    if text == "If you don't have enough cards in your graveyard or a Food on the battlefield, you can't choose to forage.":
        return "shared:forage"
    if text.startswith("Eldrazi and Scion are each separate creature types."):
        return "shared:scion"
    if text.startswith("A permanent card is an artifact, battle, creature, enchantment, land, or planeswalker card. Tokens are not cards,") and "having descended" in text:
        return "shared:descend"
    if text == "Tokens exiled this way will cease to exist and cannot be cast.":
        return "shared:exiled"
