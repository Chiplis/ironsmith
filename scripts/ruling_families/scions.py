"""Eldrazi token abilities, stack use and activation restrictions."""

# Frozen ruling IDs. Only include no-stack cases with the setup and side effects
# tested by the corresponding named scenarios.
_MANA = {
    1846, 1847, 4017, 4611, 4650, 4867, 5673, 6261, 11541, 14382, 14383,
    14384, 18761, 20166, 20560, 21531, 29470, 29839, 30417, 30419, 30420,
    30807, 32430, 35880, 35929, 41102, 43357, 47534, 49092, 49093, 49813,
    50045, 50890, 53182, 53183, 55936, 56253, 57539, 57540, 57543, 58130,
    59590, 70446, 72847, 73422, 75868,
}
_ENTRY = {1389: 1, 9107: 2, 47408: 1, 50042: 3, 50046: 3, 51385: 1}
_DIES = {10217: 3, 44129: 1}
_SCIONS = {
    "Adverse Conditions": 1, "Blight Herder": 3, "Blisterpod": 1, "Brood Butcher": 1,
    "Brood Monitor": 3, "Call the Scions": 2, "Carrier Thrall": 1,
    "Catacomb Sifter": 1, "Drowner of Hope": 2, "Eldrazi Skyspawner": 1,
    "Eyeless Watcher": 2, "From Beyond": 1, "Grave Birthing": 1,
    "Incubator Drone": 1, "Spawning Bed": 3, "Void Attendant": 1,
}


# Count printed activated abilities independently of reminder text.
# The two land entries have mana abilities.
_PRINTED = {232: 1, 580: 2, 1090: 1, 4676: 1, 4730: 2, 8855: 1, 15772: 1,
            21990: 1, 27850: 1, 30085: 1, 32452: 1, 36036: 1, 36037: 1,
            39146: 3, 47373: 1, 48607: 1, 48622: 1, 51303: 1, 54078: 1,
            64130: 2, 65503: 1, 67340: 1, 76221: 1, 76851: 1, 76853: 1}


def select(row, card):
    text = row["comment"].translate(str.maketrans("’“”", "'\"\""))
    name, i = row["card"], row["id"]
    if i in _PRINTED:
        return f"printed:{_PRINTED[i]}"
    if i in _MANA:
        return "mana"
    if i in _ENTRY:
        return f"entry:{_ENTRY[i]}"
    if i in _DIES:
        return f"dies:{_DIES[i]}"
    if i in (15956, 52711, 76249):
        return "ordinary"
    if i in (76790, 76791):
        return "druid"
    if i in (18694, 18695):
        return "drowner"
    if i in (8766, 8767, 29047):
        return "spawn"
    if i == 645 or text.startswith("Some instants and sorceries that create Eldrazi Scions require targets."):
        return "invalid" if name == "Adverse Conditions" else "shared:invalid"
    if i == 28372 or text.startswith("Eldrazi Scions are similar to Eldrazi Spawn"):
        if name == "Deathless Behemoth":
            return "return"
        if name in _SCIONS:
            return f"scion:{_SCIONS[name]}"
    if text.startswith("Activated abilities contain a colon. They're generally written") and text.endswith((
        "in their reminder text.",
        "An activated mana ability is one that produces mana as it resolves, not one that costs mana to activate.",
    )):
        return "shared:types"
    if text in (
        "An activated mana ability is one that produces mana as it resolves, not one that costs mana to activate.",
        "A mana ability is an ability that produces mana, not an ability that costs mana.",
        "A mana ability is an ability that (1) isn't a loyalty ability, (2) doesn't target, and (3) could add mana when it resolves.",
    ):
        return "shared:types"
