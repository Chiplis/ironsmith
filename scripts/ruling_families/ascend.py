"""Ascend, world enchantments and designation-dependent abilities."""

SPELLS = {"Golden Demise", "Secrets of the Golden City", "Expel from Orazca",
          "Pride of Conquerors", "Vona's Hunger"}


def select(row, card):
    t = row["comment"].replace("’", "'")
    name = row["card"]
    if t.startswith("This has the supertype world. When a world permanent enters"):
        return "world"
    if t.startswith("If you cast a spell with ascend,"):
        return "shared:spell" if name == "Arch of Orazca" else "spell"
    if t.startswith("Once you have the city's blessing, you have it for the rest"):
        return "permanent"
    if t.startswith("If your tenth permanent enters the battlefield and then a permanent leaves"):
        return "shared:zero" if name in SPELLS else "zero"
    if t.startswith("Ascend on a permanent isn't a triggered ability"):
        return "land"
    if t.startswith("If you control ten permanents but don't control a permanent or resolving spell with ascend"):
        return "below"
    return {
        21978: "decline",
        27895: "demise",
        50015: "pride",
        32499: "initiative",
        55501: "initiative",
        25136: "power",
        25137: "one",
    }.get(row["id"])
