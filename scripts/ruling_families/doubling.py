"""Triggered ability copies and multiple resolutions."""

_CASES = {
    161: ("Aboleth Spawn", "aboleth"),
    162: ("Aboleth Spawn", "aboleth"),
    163: ("Aboleth Spawn", "aboleth"),
    238: ("Abstruse Archaic", "copycost"),
    6228: ("Bifur, Melodic Rider", "targets"),
    6230: ("Bifur, Melodic Rider", "linked"),
    6233: ("Bifur, Melodic Rider", "sum"),
    11181: ("Chief of the Wilds", "sum"),
    11961: ("Cloud, Midgar Mercenary", "targets"),
    11962: ("Cloud, Midgar Mercenary", "linked"),
    11963: ("Cloud, Midgar Mercenary", "sum"),
    18919: ("Dungeon Delver", "room"),
    18923: ("Dungeon Delver", "room"),
    19436: ("Echoes of Eternity", "sum"),
    23898: ("Firebender Ascension", "attack"),
    28387: ("Grave Pact", "pact"),
    29732: ("Hama Pashar, Ruin Seeker", "room"),
    36151: ("Katara, the Fearless", "sum"),
    40051: ("Lwaxana Troi, Charming Guest", "targets"),
    40052: ("Lwaxana Troi, Charming Guest", "targets"),
    42570: ("Mirror Room // Fractured Realm", "face"),
    42571: ("Mirror Room // Fractured Realm", "face"),
    42579: ("Mirror Room // Fractured Realm", "targets"),
    42582: ("Mirror Room // Fractured Realm", "linked"),
    42588: ("Mirror Room // Fractured Realm", "sum"),
    42589: ("Mirror Room // Fractured Realm", "face"),
    45945: ("Nykthos Paragon", "once"),
    46822: ("Ondu Spiritdancer", "spirit"),
    46825: ("Ondu Spiritdancer", "spirit"),
    46827: ("Ondu Spiritdancer", "spirit"),
    46828: ("Ondu Spiritdancer", "spirit"),
    46829: ("Ondu Spiritdancer", "spirit"),
    47894: ("Panoptic Projektor", "face"),
    47896: ("Panoptic Projektor", "targets"),
    48613: ("Peter Parker's Camera", "copycost"),
    61924: ("Splinter, Radical Rat", "sum"),
    65510: ("Tawnos, Urza's Apprentice", "copycost"),
    67346: ("The Peregrine Dynamo", "copycost"),
    69579: ("Traveling Chocobo", "sum"),
    75737: ("Wizard's Staff", "linked"),
    75738: ("Wizard's Staff", "sum"),
    76153: ("Wulfgar of Icewind Dale", "attack"),
}


def select(row, card):
    case = _CASES.get(row["id"])
    if case and row["card"] == case[0]:
        return case[1]
