"""Storm, replicate, copied Rooms and the non-copyable kicker payment."""
_COMMANDER = {"Echo Storm", "Empyrial Storm", "Fury Storm", "Genesis Storm", "Skull Storm"}


def select(row, card):
    name = row["card"]
    t = row["comment"].lower().translate(str.maketrans("’“”", "'\"\"")).strip()
    text = card.get("oracle_text", "").lower()
    if t == "if a card or token enters as a copy of a permanent, the new permanent isn't kicked, even if the original was.":
        # Nonpermanents cannot themselves be the donor for this example.
        if any(x in card["type_line"] for x in ("Instant", "Sorcery", "Aura")) or name == "Coralhelm Chronicler":
            return "shared:kicked"
        return None  # Ordinary permanent donors covered by kicker.py
    if t.startswith("if a spell or ability would create a copy of a room spell on the stack,") and "Room" in card["type_line"]:
        return "room"
    if name in _COMMANDER:
        if t.startswith("each storm's triggered ability can copy"):
            return "commander:gone"
        if t.startswith("each storm's triggered ability counts only"):
            return "commander:late"
        if t.startswith("if you have multiple commanders, you'll copy this spell"):
            return "commander:partners"
        if t.startswith("if your commander was countered, that time you cast it still counts."):
            return "commander:countered"
        if t.startswith("the copies are created on the stack, so they're not"):
            return "commander:uncast"
        return None
    for kind in ("replicate", "gravestorm", "storm"):
        if any(line == kind or line.startswith(kind + " ") for line in text.splitlines()):
            break
    else:
        return None
    if t.startswith(("the triggered ability that creates the copies can itself be countered", "the replicate triggered ability that creates the copies can itself be countered")):
        return kind + ":stifle"
    if t.startswith("a copy of a spell can be countered like any other spell") and kind != "storm" and f"with {kind}" in t:
        return kind + ":independent"
    if kind == "replicate":
        if t.startswith("the copies that replicate creates are created on the stack"):
            return kind + ":uncast"
        if t.startswith(("as the replicate triggered ability resolves, you'll copy " + name.lower(), "you'll copy " + name.lower() + " for each time you paid its replicate cost")):
            return kind + ":gone"
    if kind == "gravestorm":
        if t.startswith("gravestorm counts all permanents put into graveyards"):
            return kind + ":history"
        if "created by its gravestorm ability are created on the stack" in t:
            return kind + ":uncast"
    if kind == "storm":
        if t.startswith("spells cast from zones other than a player's hand and spells that were countered"):
            return kind + ":history"
        if "put directly onto the stack" in t and "won't be counted by other spells with storm" in t:
            return kind + ":uncast"
        if name == "Aeve, Progenitor Ooze" and t.startswith("the storm copies enter the battlefield one by one"):
            return kind + ":ooze"
    return None
