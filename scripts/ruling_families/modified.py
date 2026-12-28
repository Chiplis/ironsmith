"""Modified status, blight payments, counters at death, infect and proliferate."""

_GRANTS = {
    "Envoy of the Ancestors": "lifelink",
    "Invigorating Hot Spring": "haste",
    "Kodama of the West Tree": "trample",
    "Red XIII, Proud Warrior": "trample",
    "Temperamental Oozewagg": "trample",
    "Skyward Spider": "flying",
    "Obstinate Gargoyle": "flying",
    "Upriser Renegade": "power",
    "Lethal Exploit": "exploit",
}

_BLIGHT = {
    "All of the -1/-1 counters must be put on a single creature.": "single",
    "If you can't place -1/-1 counters on any creatures you control": "empty",
    "The creature you choose to put -1/-1 counters on doesn't have to have enough toughness": "fatal",
    "Once you've announced that you're casting a spell or activating an ability, players can't take actions until you've finished doing so. Notably, opponents can't try to destroy or otherwise remove your creatures to stop you from blighting": "priority",
}

_PROLIFERATE = {
    13087: "twice", 13088: "twice",
    25342: "fuel", 25343: "fuel",
    32924: "tide",
    41063: "martyr", 48049: "lethal", 71702: "lethal",
    60240: "smell", 60241: "smell", 60245: "required",
    62013: "sickness", 62014: "sickness", 73812: "volt",
}


def select(row, card):
    text = row["comment"].replace("’", "'")
    name = row["card"]
    if row["id"] in _PROLIFERATE and "proliferat" in text:
        return _PROLIFERATE[row["id"]]
    if text.startswith("A creature with a counter on it is considered modified no matter"):
        return _GRANTS.get(name, "shared:modified")
    if text.startswith("If a creature that has +1/+1 counters on it receives enough -1/-1 counters") and "when it died" in text:
        return "shared:snapshot"
    for prefix, mode in _BLIGHT.items():
        if text.startswith(prefix):
            # Use the printed blight payment whenever it has the relevant amount.
            if name == "Champion of the Weird":
                return mode
            if mode in ("empty", "priority") and name in ("Sting-Slinger", "Gristle Glutton", "Dawnhand Dissident"):
                return mode
            return "shared:" + mode
    if text.startswith("If this creature gets enough -1/-1 counters put on it") and "modular will put" in text:
        return "modular"
    if row["id"] in (56847, 76587):
        return "modular"
    if name.endswith(" Hatchling") and ("no -1/-1 counters on it when" in text or "two -1/-1 counters from the Hatchling" in text):
        return "hatchling"
    if text.startswith("If damage from a source with infect that would be dealt to a player is prevented"):
        mode = "prevent"
    elif text.startswith("The -1/-1 counters remain on the creature indefinitely."):
        mode = "remain"
    else:
        return None
    if name in {"Carrion Call", "Grafted Exoskeleton", "Tainted Strike", "Trigon of Infestation", "Vector Asp"}:
        return "shared:" + mode
    return mode
