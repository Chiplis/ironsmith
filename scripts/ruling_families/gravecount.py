"""Graveyard counts at announcement, entry, trigger and resolution."""

import re


def select(row, card):
    n = row["card"].split(" // ")[0]
    t = row["comment"].lower().replace("’", "'").replace("“", '"').replace("”", '"')
    oracle = card.get("oracle_text", "")
    if t.startswith(("because tokens aren't cards, they never count for undergrowth", "creature cards with other types, such as artifact creature cards, count for undergrowth", "the value of x is determined only as the undergrowth")):
        return "shared:under" if n in ("Mausoleum Secrets", "Hatchery Spider") else "under"
    if t.startswith('cards with the ability word "fathomless descent"'):
        return "permanent" if n in ("Terror Tide", "Song of Stupefaction", "Chupacabra Echo", "Souls of the Lost") else "shared:permanent"
    if t.startswith("check to see if there are two or more instant and/or sorcery cards in your graveyard"):
        return "mastery" if n in ("Gideon's Phalanx", "Kytheon's Tactics", "Dark Dabbling", "Exquisite Firecraft", "Swift Reckoning", "Send to Sleep", "Animist's Awakening") else "shared:mastery"
    if t.startswith(("an ability that offers a bonus if an opponent has eight or more cards", "in a multiplayer game, once an opponent leaves the game, they won't be considered")):
        if n in ("Anticognition", "Lullmage's Domination"):
            return "shared:eight"
        if n in ("Blackbloom Rogue", "Soaring Thought-Thief", "Mind Carver", "Merfolk Windrobber", "Relic Golem", "Nimana Skitter-Sneak"):
            return "eight"
    if n in ("Barrowgoyf", "Polygoyf", "Tarmogoyf", "Pyrogoyf", "Nethergoyf", "Nighthawk Scavenger", "Consuming Blob") and ("counts card types, not cards" in t or "card types that can" in t or "kindred" in t):
        return "types"
    if "harmonize" in t:
        for prefix,key in (("a spell cast using harmonize will always", "exit"), ("if a card with harmonize is put", "priority"), ("tapping a creature won't reduce", "colored"), ("you can cast a spell using harmonize", "never"), ("you must still follow any timing", "timing"), ('"harmonize [cost]" means', "cost")):
            if t.startswith(prefix):
                if n == "Songcrafter Mage":
                    return "shared:harmony:" + key + ":{5}{U}"
                m = re.search(r"Harmonize ((?:\{[0-9WUBRGX]+\})+)", oracle)
                if m:
                    return "harmony:" + key + ":" + m[1]
    for prefix,key in (("if a card has multiple instances of flashback", "multiple"), ("if a card with no mana cost gains flashback", "none"), ("if you cast a spell with flashback, you can't pay", "additional")):
        if t.startswith(prefix):
            own = n in ("Past in Flames","Return the Past","Lier, Disciple of the Drowned","Flashback","Snapcaster Mage","Slickshot Lockpicker","Backdraft Hellkite","Dralnu, Lich Lord","Katilda and Lier","Archmage's Newt")
            return ("" if own else "shared:") + "grant:" + key
    return {
        27988:"self",71209:"self",43185:"under",43227:"millipede",
        10504:"threshold",10531:"threshold",15980:"soil",15981:"soil",52569:"soil",69611:"soil",53220:"threshold",28954:"threshold",38918:"threshold",
        21969:"eight",66024:"eight",2484:"mastery",2485:"mastery",26732:"mastery",22166:"mastery",
        8910:"bruvac",12365:"once",27428:"nonlands",63401:"rad",46625:"arbor",52240:"mole",52241:"mole",
        13041:"types",13042:"bolt",65385:"bolt",42101:"delirium",71399:"delirium",
    }.get(row["id"])
