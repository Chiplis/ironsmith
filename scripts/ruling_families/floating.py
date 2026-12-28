"""Mana retention, mandatory production, predefined producers and spending limits."""

_KEEP = {
    "Ashling, Flame Dancer": "red",
    "Electro, Assaulting Battery": "red",
    "Leyline Tyrant": "red",
    "Fangorn, Tree Shepherd": "green",
    "Omnath, Locus of Mana": "green",
    "Kruphix, God of Horizons": "colorless",
    "Horizon Stone": "colorless",
    "Omnath, Locus of the Void": "colorless",
    "Omnath, Locus of All": "black",
    "Ozai, the Phoenix King": "convert-red",
    "Upwelling": "both",
}


def select(row, card):
    n, t = row["card"], row["comment"]
    if n in _KEEP:
        if "restrictions or riders" in t:
            return "rider:" + _KEEP[n]
        if ("keep unspent" in t or "retain unspent" in t
                or ("leaves the battlefield" in t and "no penalty" in t)):
            return "keep:" + _KEEP[n]
    if t.startswith("Heartwood tokens are a kind of predefined token"):
        return "heartwood"
    if "mana whether you want it or not" in t or "mana whether they want it or not" in t:
        return "mandatory"
    if n.endswith(" Mana Battery") and t == "Can be tapped even if it has no counters.":
        return "battery"
    if n == "Yurlok of Scorch Thrash" and ("life loss" in t or "loss of life" in t):
        return "burn"
    if n == "Bloom Tender" and ("colorless mana" in t or "one mana" in t or "For each color" in t):
        return "vivid"
    if n == "Elemental Resonance" and ("uses the stack" in t or "first main phase" in t):
        return "mandatory"
    if n == "Black Market" and "not optional" in t:
        return "mandatory"
    if n == "Glissa Sunseeker" and "unspent mana" in t:
        return "exact"
    if n == "Avid Reclaimer" and "anything to spend" in t:
        return "nissa"
    if n == "Captain Lannery Storm" and "nothing to spend" in t:
        return "treasure"
    if n in {"Savage Ventmaw", "Radha, Heir to Keld"} and ("mana won't be lost" in t or "before blockers" in t):
        return "attack"
    if n in {"Cargo Ship", "Ambulatory Reactor", "Steelswarm Operator", "Sunken Citadel",
             "Power Depot", "Brotherhood Headquarters"} and ("sources” include" in t or
             '"Land sources"' in t or "artifact source" in t or "artifact cards in other zones" in t):
        return "source"
    if n in {"Sunken Citadel", "Boommobile"} and "same ability" in t:
        return "divide"
    if n in {"Ally Encampment", "White Lotus Hideout", "Tournament Grounds",
             "Corrupted Crossroads"} and "produced by" in t and "spent" in t:
        return "subtype"
    if n in {"Ancient Ziggurat", "Somberwald Sage", "Beastcaller Savant"} and (
            "activated abilities" in t or "creature tokens" in t):
        return "creature"
    if n == "Doubling Cube" and "aren't copied" in t:
        return "double"
