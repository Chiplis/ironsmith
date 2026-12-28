"""Announcements of X and hybrid choices and their payment or resolution consequences."""

_CASES = {
    7822: ("Bonfire of the Damned", "multiple"),
    14381: ("Cryptic Trilobite", "multiple"),
    16060: ("Decree of Justice", "multiple"),
    20993: ("Entreat the Angels", "multiple"),
    74040: ("Walking Ballista", "multiple"),
    26137: ("Gelatinous Genesis", "multiple"),
    13800: ("Crackle with Power", "multiple"),
    18559: ("Dregs of Sorrow", "zero"),
    12787: ("Conflagrate", "zero"),
    43905: ("Multiple Choice", "zero"),
    56685: ("Scorched Earth", "zero"),
    71333: ("Unexpectedly Absent", "zero"),
    13940: ("Crater's Claws", "zero"),
    19592: ("Eidolon of the Great Revel", "trigger"),
    19869: ("Elementalist's Palette", "trigger"),
    21574: ("Etherium Spinner", "trigger"),
    37493: ("Kozilek's Unsealing", "trigger"),
    41893: ("Metallurgic Summonings", "trigger"),
    59623: ("Skittering Cicada", "trigger"),
    66254: ("Teval, Arbiter of Virtue", "trigger"),
    76609: ("Zaffai, Thunder Conductor", "trigger"),
    76669: ("Zaxara, the Exemplary", "trigger"),
    30629: ("Herald of Kozilek", "price"),
    52899: ("Reidane, God of the Worthy // Valkmira, Protector's Shield", "price"),
    61268: ("Spectacle Mage", "price"),
    39875: ("Lullmage's Domination", "price"),
    59876: ("Skyrider Elf", "converge"),
    64577: ("Sweep the Skies", "converge"),
    50244: ("Prismatic Ending", "converge"),
    6677: ("Blast Zone", "activate"),
    11519: ("Citanul Flute", "activate"),
    75264: ("Wildgrowth Archaic", "hybrid"),
    69942: ("Troyan, Gutsy Explorer", "mana"),
    69311: ("Tower Worker", "mana"),
    5099: ("Banefire", "counter"),
    41647: ("Mental Misstep", "counter"),
    42429: ("Minor Misstep", "counter"),
    61314: ("Spell Blast", "counter"),
}


def select(row, card):
    entry = _CASES.get(row["id"])
    if entry and entry[0] == row["card"]:
        return entry[1]
    return None
