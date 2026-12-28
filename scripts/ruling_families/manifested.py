"""Face-down cards, manifest dread and turning permanents face up."""

_CASES = {
    1454: ("Akroma, Angel of Fury", "cast"),
    2219: ("Ancient Ooze", "colorless"),
    12621: ("Concealed Weapon", "weapon"),
    13991: ("Creeping Peeper", "mana"),
    14345: ("Cryptic Coat", "coat"),
    14518: ("Cultivator Drone", "mana"),
    17328: ("Disdainful Stroke", "cast"),
    20740: ("Endrek Sahr, Master Breeder", "cast"),
    21620: ("Etrata, Deadly Fugitive", "borrowed"),
    32329: ("Illithid Harvester // Plant Tadpoles", "alien"),
    32330: ("Illithid Harvester // Plant Tadpoles", "alien"),
    32337: ("Illithid Harvester // Plant Tadpoles", "alien"),
    32338: ("Illithid Harvester // Plant Tadpoles", "alien"),
    32339: ("Illithid Harvester // Plant Tadpoles", "alien"),
    32340: ("Illithid Harvester // Plant Tadpoles", "alien"),
    34672: ("Ixidron", "ixidron"),
    34673: ("Ixidron", "ixidron"),
    36358: ("Keeper of the Lens", "inspect"),
    36359: ("Keeper of the Lens", "inspect"),
    36360: ("Keeper of the Lens", "inspect"),
    38402: ("Lens of Clarity", "inspect"),
    38403: ("Lens of Clarity", "inspect"),
    39909: ("Lumbering Laundry", "inspect"),
    39910: ("Lumbering Laundry", "inspect"),
    49348: ("Planar Guide", "endstep"),
    51064: ("Qarsi Deceiver", "mana"),
    51066: ("Qarsi Deceiver", "mana"),
    51067: ("Qarsi Deceiver", "mana"),
    58131: ("Shaman of Forgotten Ways", "mana"),
    64216: ("Supplant Form", "copy"),
    67812: ("Thieving Amalgam", "borrowed"),
    68709: ("Tin Street Gossip", "mana"),
    69005: ("Tomb of the Spirit Dragon", "colorless"),
    70081: ("Tunnel Tipster", "endstep"),
    70798: ("Ugin's Construct", "colorless"),
    71979: ("Valgavoth's Onslaught", "dread"),
    71982: ("Valgavoth's Onslaught", "dread"),
}


def select(row, card):
    entry = _CASES.get(row["id"])
    if entry and row["card"] == entry[0]:
        return entry[1]
