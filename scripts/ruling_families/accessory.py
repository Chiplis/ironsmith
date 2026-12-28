"""Equipment, attachment restrictions and granted abilities."""

_CASES = {
    242: ("Abuelo, Ancestral Echo", "shared:awakening:equip"),
    243: ("Abuelo, Ancestral Echo", "shared:awakening:base"),
    246: ("Abuelo, Ancestral Echo", "shared:awakening:crew"),
    15182: ("Dance of the Manse", "manse"),
    15183: ("Dance of the Manse", "manse"),
    15186: ("Dance of the Manse", "manse"),
    3491: ("Armed with Proof", "animate"),
    3634: ("Arterial Alchemy", "animate"),
    7432: ("Bludgeon Brawl", "animate"),
    7434: ("Bludgeon Brawl", "animate"),
    15162: ("Dan Lewis", "animate"),
    15170: ("Dan Lewis", "animate"),
    19106: ("Dwalin, Weaponmaster", "hone"),
    19107: ("Dwalin, Weaponmaster", "hone"),
    19108: ("Dwalin, Weaponmaster", "hone"),
    30339: ("Heavy Arbalest", "granted"),
    52323: ("Razor Boomerang", "granted"),
    52326: ("Razor Boomerang", "granted"),
    75806: ("Wolfhunter's Quiver", "granted"),
    75808: ("Wolfhunter's Quiver", "granted"),
    15124: ("Dalakos, Crafter of Wonders", "equipped"),
    37336: ("Koll, the Forgemaster", "equipped"),
    37337: ("Koll, the Forgemaster", "equipped"),
    62882: ("Stone Haven Outfitter", "equipped"),
    62883: ("Stone Haven Outfitter", "equipped"),
    62884: ("Stone Haven Outfitter", "equipped"),
    12156: ("Codsworth, Handy Helper", "move"),
    12159: ("Codsworth, Handy Helper", "move"),
    73944: ("Vulshok Battlemaster", "move"),
    73946: ("Vulshok Battlemaster", "move"),
    23562: ("Fiery Annihilation", "exile"),
    23563: ("Fiery Annihilation", "exile"),
    28879: ("Grip of Phyresis", "grip"),
    71958: ("Valduk, Keeper of the Flame", "count"),
    71959: ("Valduk, Keeper of the Flame", "count"),
    76173: ("Wyleth, Soul of Steel", "count"),
    29004: ("Group Project", "tap"),
    64504: ("Swallow Whole", "tap"),
    12160: ("Codsworth, Handy Helper", "mana"),
    45086: ("Nexos", "mana"),
    54930: ("Rosheen Meanderer", "mana"),
}


def select(row, card):
    entry = _CASES.get(row["id"])
    if entry and entry[0] == row["card"]:
        return entry[1]
    return None
