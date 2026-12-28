"""Counter selection, infect, poison thresholds and the Ring emblem."""


def select(row, card):
    t = row["comment"].lower().replace("’", "'")
    n = row["card"]
    oracle = card.get("oracle_text", "").lower()
    if t.startswith("you don't have to choose every permanent or player that has a counter"):
        if n in {"Flensing Raptor", "Expand the Sphere", "Venser, Corpse Puppet",
                 "Tekuthal, Inquiry Dominus"} or "proliferate" not in oracle:
            return None
        return "twice" if "proliferate twice" in oracle else "select"
    if n == "Grim Affliction" and t.startswith("you may choose the creature you put the -1/-1 counter"):
        return "grim"
    if t.startswith("the ring gains its abilities in order") and "the ring tempts you" in oracle:
        return "ring"
    if t.startswith(("infect's effect applies to any damage", "damage from a source with infect affects planeswalkers normally.",
                     "damage that a creature with infect deals doesn't result")) and "infect" in oracle:
        return "infect"
    if t.startswith("a player is poisoned if that player has one or more poison counters."):
        return {"Chained Throatseeker": "attack", "Septic Rats": "rats", "Corrupted Resolve": "resolve",
                "Viridian Betrayers": "threshold"}.get(n)
    if n == "Septic Rats" and t.startswith("septic rats gets a maximum"):
        return "rats"
    if n == "Anoint with Affliction" and t.startswith(("as anoint with affliction resolves", "you may choose to target a creature that has mana value")):
        return "corrupted"
    if n == "Pistus Strike":
        if t.startswith("if the creature is an illegal target"):
            return "illegal"
        if t.startswith("if the creature with flying regenerates or has indestructible"):
            return "indestructible"
    if n == "Phyrexian Unlife" and t.startswith("phyrexian unlife won't affect damage"):
        return "unlife"
    if "triggered ability gives only one counter of each kind" in t and n in {"Maulfist Revolutionary", "Skyship Plunderer"}:
        return "one-each"
    if n == "Aether Snap" and t.startswith("counters on objects that aren't permanents"):
        return "snap"
    if n == "Reaper of Sheoldred" and t.startswith("the source's controller will get one poison counter"):
        return "reaper"
    if t.startswith("if a creature with wither or infect deals damage") and n in {"Nest of Scarabs", "Obelisk Spider", "Defiant Greatmaw"}:
        return "credited"
    if n == "Nested Ghoul" and "infect deals damage" in t:
        return "ghoul"
    if n == "Solemnity" and t.startswith("damage from a source with infect has no effect"):
        return "solemnity"
    if n == "Melira's Keepers" and t.startswith("damage from a source with infect has no effect"):
        return "keepers"
    if n == "Vizier of Remedies" and t.startswith("if a creature you control is dealt damage by a source with wither or infect"):
        return "vizier"
    if n == "Swans of Bryn Argoll" and t.startswith("if a creature with wither would deal damage"):
        return "swans"
    return None
