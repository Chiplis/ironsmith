"""Entry choices, exploit sacrifices, linked abilities and event counts."""


def select(row, card):
    name = row["card"]
    r = row["comment"].lower().replace("’", "'")
    face = (card.get("card_faces") or [card])[0]
    t = face.get("oracle_text", "").lower()
    if "exploit" in r and "exploit" in t:
        if r.startswith(
            "you can't sacrifice more than one creature to any one exploit"
        ):
            return "sac:one"
        if r.startswith(
            "you choose whether to sacrifice a creature and which creature"
        ):
            return "sac:choice"
        if r.startswith("you can sacrifice the creature with exploit"):
            return "sac:self"
        if r.startswith(
            (
                "if the creature with exploit isn't on the battlefield",
                "if colonel autumn isn't on the battlefield",
            )
        ):
            return "sac:left"
        if r.startswith("a creature with exploit"):
            return "sac:event"
    if "riot" in t and name != "Domri, Chaos Bringer":
        if r.startswith("riot is a replacement"):
            return "riot:entry"
        if r.startswith("if a creature entering the battlefield has riot"):
            return "riot:blocked"
        if r.startswith(
            "if a creature enters the battlefield with two instances of riot"
        ):
            return "riot:twice"
        if r.startswith(
            (
                "if you choose for a creature with riot",
                "once a creature with riot has entered",
            )
        ):
            return "riot:lasting"
    if (
        r.startswith(
            (
                "if multiple cards leave your graveyard at the same time",
                "if multiple creature cards leave your graveyard at the same time",
            )
        )
        and "trigger only once" in r
        and "level 2" not in r
        and "graveyard" in t
    ):
        return "batch"
    if r.startswith(
        "if a triggered ability is linked to a second ability"
    ) and name in {
        "Annie Joins Up",
        "Chief of the Wilds",
        "Delney, Streetwise Lookout",
        "Echoes of Eternity",
        "Elesh Norn, Mother of Machines",
        "Katara, the Fearless",
        "Naban, Dean of Iteration",
        "Panharmonicon",
        "Splinter, Radical Rat",
        "Starfield Vocalist",
        "Traveling Chocobo",
        "Twinflame Travelers",
        "Virtue of Knowledge // Vantress Visions",
        "Yarok, the Desecrated",
    }:
        return "linked"
    if r.startswith("multiple instances of evolve trigger separately"):
        return "evolve:twice"
    if r.startswith("when comparing the stats of the two creature for evolve"):
        return "evolve:compare"
    if (
        name in {"Renegade Krasis", "Watchful Radstag", "Fathom Mage"}
        and "evolve ability" in r
    ):
        return "evolve:count" if "replacement effect" in r else "evolve:placed"
    return {
        6372: "familiar",
        10946: "imps",
        11732: "cleaver",
        14871: "wombat",
        54127: "count",
        71450: "fury",
    }.get(row["id"])
