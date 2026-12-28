"""Named ruling scenarios from Sword of Wealth and Power through Tamiyo."""

_CASES = {
    64718: ("Sword of Wealth and Power", "sword"),
    64720: ("Sword of the Ages", "sword"),
    64723: ("Sword of the Meek", "sword"),
    64724: ("Sword of the Meek", "sword"),
    64742: ("Sydri, Galvanic Genius", "gift"),
    64759: ("Sygg, Wanderwine Wisdom // Sygg, Wanderbrine Shield", "gift"),
    64797: ("Sylvan Primordial", "primordial"),
    64799: ("Sylvan Primordial", "primordial"),
    64903: ("Synthetic Destiny", "destiny"),
    64942: ("Syr Vondam, Sunstar Exemplar", "depart"),
    64944: ("Syrix, Carrier of the Flame", "depart"),
    64945: ("Syrix, Carrier of the Flame", "depart"),
    65243: ("Tameshi, Reality Architect", "depart"),
    64946: ("Sythis, Harvest's Hand", "cast"),
    65196: ("Talion, the Kindly Lord", "cast"),
    65198: ("Talion, the Kindly Lord", "cast"),
    64999: ("Tablet of Discovery", "tablet"),
    65050: ("Taigam, Ojutai Master", "rebound"),
    65051: ("Taigam, Ojutai Master", "rebound"),
    65054: ("Taigam, Ojutai Master", "rebound"),
    65057: ("Taigam, Ojutai Master", "rebound"),
    65063: ("Tainted Adversary", "reflex"),
    65195: ("Talion's Messenger", "reflex"),
    65069: ("Tainted Aether", "choice"),
    65070: ("Tainted Aether", "choice"),
    65071: ("Tainted Aether", "choice"),
    65096: ("Tainted Specter", "choice"),
    65116: ("Tajuru Archer", "choice"),
    65131: ("Tajuru Preserver", "preserver"),
    65132: ("Tajuru Preserver", "preserver"),
    65165: ("Takklemaggot", "aura"),
    65166: ("Takklemaggot", "aura"),
    65167: ("Takklemaggot", "aura"),
    65168: ("Takklemaggot", "aura"),
    65170: ("Talara's Bane", "hand"),
    65174: ("Tale's End", "hand"),
    65181: ("Talent of the Telepath", "talent"),
    65182: ("Talent of the Telepath", "talent"),
    65184: ("Talent of the Telepath", "talent"),
    65241: ("Tamanoa", "source"),
    65244: ("Tamiyo Meets the Story Circle", "clues"),
    65281: ("Tamiyo, the Moon Sage", "tamiyo"),
    65284: ("Tamiyo, the Moon Sage", "tamiyo"),
    65285: ("Tamiyo, the Moon Sage", "tamiyo"),
}


def select(row, card):
    entry = _CASES.get(row["id"])
    if entry and entry[0] == row["card"]:
        return entry[1]
    return None
