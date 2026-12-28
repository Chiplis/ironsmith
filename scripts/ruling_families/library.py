"""Shared library actions, plus real spells whose printed order is observable."""


def select(row, card):
    text = row["comment"].replace("’", "'").replace("“", '"').replace("”", '"')
    for prefix, scenario in (
        ("If an ability instructs a creature to explore, its controller reveals", "explore"),
        ("If a resolving spell or ability instructs a specific creature to explore but that creature has left", "departed"),
        ("Some spells or abilities might cause a creature to explore multiple times in a row.", "twice"),
        ("In some unusual cases, noncreature permanents may explore.", "noncreature"),
        ("Once an ability that causes a creature to explore begins to resolve,", "atomic"),
        ("When you scry, you may put all the cards you look at back on top", "scry"),
        ("You choose how to order cards returned to your library after scrying", "order"),
        ("When you surveil, you may put all the cards you look at back on top", "surveil"),
        ('Because the "search" requires you to find a card with certain characteristics,', "quality"),
        ("If a player has fewer cards remaining in their library than the number of rad counters", "short"),
        ("There is an inherent triggered ability associated with having rad counters.", "radiation"),
    ):
        if text.startswith(prefix):
            return scenario
    # Only literal targeted spells here. Some cards have this general ruling
    # but have no targets or don't actually scry/surveil themselves.
    if text.startswith(("Scry appears on some spells and abilities with one or more targets.",
                        "Some spells that instruct you to surveil require targets.")):
        if row["card"] in {"Magma Jet", "Bolt of Keranos", "Spark Jolt", "Battlewise Valor",
                           "Lost in a Labyrinth", "Titan's Strength", "Voyage's End",
                           "Fated Conflagration", "Fated Infatuation", "Dazzling Lights",
                           "Price of Fame", "Unexplained Disappearance"}:
            return "illegal"
    if text.startswith("You perform the actions stated on a card in sequence."):
        if row["card"] in {"Consider", "Curate", "Notion Rain", "Read the Bones", "Preordain"}:
            return "then-draw"
    return None
