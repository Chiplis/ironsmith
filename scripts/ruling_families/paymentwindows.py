"""Escape, additional costs, buyback, kicker, and timing of payments."""

_CASES = {
    7111: ("Blood Tribute", "kicker"),
    7899: ("Boon of Erebos", "payment"),
    11811: ("Cling to Dust", "escape"),
    12491: ("Commandeer", "buyback"),
    12757: ("Confession Dial", "granted"),
    12760: ("Confession Dial", "quoted"),
    16671: ("Desdemona, Freedom's Edge", "granted"),
    16674: ("Desdemona, Freedom's Edge", "quoted"),
    20814: ("Energy Field", "buyback"),
    20970: ("Entish Restoration", "payment"),
    24544: ("Flowstone Flood", "buyback"),
    25226: ("From the Catacombs", "escape"),
    27574: ("Goblin Barrage", "kicker"),
    29256: ("Guardian of the Great Door", "payment"),
    36573: ("Kess, Dissident Mage", "buyback"),
    37651: ("Kroxa, Titan of Death's Hunger", "titan"),
    37652: ("Kroxa, Titan of Death's Hunger", "titan"),
    40273: ("Magma Burst", "kicker"),
    41582: ("Memory Crystal", "buyback"),
    44396: ("Nahiri's Wrath", "madness"),
    48808: ("Phlage, Titan of Fire's Fury", "titan"),
    48809: ("Phlage, Titan of Fire's Fury", "titan"),
    48938: ("Phyrexian Purge", "payment"),
    51294: ("Quicksilver Amulet", "payment"),
    54281: ("Rite of Replication", "kicker"),
    55300: ("Rushing River", "kicker"),
    55358: ("Ruthless Disposal", "madness"),
    59805: ("Skyclave Shade", "kicker"),
    59950: ("Slaughter", "buyback"),
    67023: ("The Grim Captain's Locker", "quoted"),
    67141: ("The Master of Keys", "granted"),
    67145: ("The Master of Keys", "quoted"),
    68841: ("Tizerus Charger", "escape"),
    68842: ("Tizerus Charger", "escape"),
    71265: ("Underworld Breach", "granted"),
    71269: ("Underworld Breach", "quoted"),
    71779: ("Uro, Titan of Nature's Wrath", "titan"),
    71780: ("Uro, Titan of Nature's Wrath", "titan"),
    74791: ("Welcome to . . . // Jurassic Park", "granted"),
    74795: ("Welcome to . . . // Jurassic Park", "quoted"),
}


def select(row, card):
    entry = _CASES.get(row["id"])
    if entry and row["card"] == entry[0]:
        return entry[1]
