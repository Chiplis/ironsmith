"""Restricted mana by zone, payment reason, and free casting permissions."""

_CASES = {
    4395: ("Automated Artificer", "source"),
    5381: ("Base Camp", "source"),
    10143: ("Castle Garenbrig", "source"),
    12058: ("Cmdr. Troi, Outgoing Empath", "free"),
    14169: ("Crucible of the Spirit Dragon", "source"),
    14170: ("Crucible of the Spirit Dragon", "rider"),
    14519: ("Cultivator Drone", "spend"),
    14661: ("Curious Homunculus // Voracious Reader", "rider"),
    15125: ("Dalakos, Crafter of Wonders", "source"),
    17325: ("Discreet Retreat", "split"),
    17326: ("Discreet Retreat", "source"),
    19458: ("Eclipsed Realms", "source"),
    19749: ("Eldrazi Temple", "source"),
    19871: ("Elementalist's Palette", "split"),
    24120: ("Flamebraider", "source"),
    30081: ("Haven of the Spirit Dragon", "rider"),
    33436: ("Interplanar Beacon", "split"),
    33527: ("Intrepid Stablemaster", "split"),
    34542: ("Isolinear Processor", "source"),
    34655: ("Ixalli's Lorekeeper", "source"),
    35103: ("Jegantha, the Wellspring", "spend"),
    36052: ("Karn, Legacy Reforged", "spend"),
    36672: ("Kheru Spellsnatcher", "free"),
    36678: ("Kheru Spellsnatcher", "free"),
    42783: ("Mishra's Workshop", "rider"),
    44107: ("Mycosynth Lattice", "spend"),
    44139: ("Myr Reservoir", "source"),
    44140: ("Myr Reservoir", "rider"),
    44143: ("Myr Superion", "spend"),
    44144: ("Myr Superion", "spend"),
    44550: ("Narset, Enlightened Master", "free"),
    46076: ("Oaken Siren", "source"),
    47542: ("Overgrown Zealot", "spend"),
    50074: ("Primal Beyond", "source"),
    50075: ("Primal Beyond", "rider"),
    54337: ("Rivaz of the Claw", "rider"),
    54782: ("Rona, Herald of Invasion // Rona, Tolarian Obliterator", "free"),
    55560: ("Sage of the Unknowable", "source"),
    57217: ("Secluded Courtyard", "source"),
    60297: ("Smokebraider", "source"),
    60590: ("Soldevi Machinist", "source"),
    65539: ("Tazri, Stalwart Survivor", "source"),
    67823: ("Thieving Varmint", "split"),
    68062: ("Thranduil's Decree", "free"),
}


def select(row, card):
    entry = _CASES.get(row["id"])
    if entry and entry[0] == row["card"]:
        return entry[1]
