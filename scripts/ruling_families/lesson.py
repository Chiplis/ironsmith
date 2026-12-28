"""Lessons, outside-game choices and companion designation."""


def select(row, card):
    t = row["comment"].replace("’", "'")
    for prefix, scenario in (
        ("If instructed to learn, you may do nothing.", "optional"),
        ("If a card is brought into the game from outside the game, it will stay", "keep"),
        ("If you bring a card into the game from outside the game in a Constructed", "sideboard"),
        ("If you bring a card into the game from outside the game in a Sealed Deck", "limited"),
        ("Although you may want to include Lessons in your sideboard", "library"),
        ("Lesson is a spell subtype found on some instant", "lesson"),
        ("Each spell with paradigm has the Lesson subtype", "lesson"),
        ("Your companion begins the game outside the game", "outside"),
        ("The requirements of the companion ability apply only to your starting deck", "condition"),
        ("The companion's other abilities apply only", "abilities"),
        ("The companion ability has no effect if the card is in your starting deck", "ordinary"),
        ("If you reveal a companion outside the game, for as long", "payment"),
        ("Paying {3} to put your companion into your hand is a special action", "special"),
        ("Before shuffling your deck to become your library, you may reveal one card", "reveal"),
        ("To satisfy Umori's companion requirement", "umori"),
        ("Your minimum deck size is forty cards for Limited events", "yorion"),
        ("Controlling a player doesn't allow", "shared:control"),
    ):
        if t.startswith(prefix):
            if scenario == "shared:control" and "outside the game" not in t:
                continue
            return scenario
    if row["card"] in {"Cunning Wish", "Burning Wish", "Living Wish", "Golden Wish", "Death Wish"} and t.startswith("In a sanctioned event,"):
        return "wish"
