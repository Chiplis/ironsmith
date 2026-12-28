"""Artifact activations, costs and persistent restrictions."""

_CASES = {
    684: ("Aeon Engine", "aeon"),
    685: ("Aeon Engine", "aeon"),
    687: ("Aeon Engine", "aeon"),
    19975: ("Elixir of Immortality", "elixir"),
    19976: ("Elixir of Immortality", "elixir"),
    19977: ("Elixir of Immortality", "elixir"),
    19978: ("Elixir of Immortality", "elixir"),
    24615: ("Folio of Fancies", "folio"),
    24616: ("Folio of Fancies", "folio"),
    14476: ("Culling Dais", "last"),
    27908: ("Golden Urn", "last"),
    44960: ("Netherborn Altar", "last"),
    67119: ("The Magic Mirror", "last"),
    54572: ("Rocket Launcher", "launcher"),
    54573: ("Rocket Launcher", "launcher"),
    54574: ("Rocket Launcher", "launcher"),
    65713: ("Tel-Jilad Stylus", "stylus"),
    65714: ("Tel-Jilad Stylus", "stylus"),
    65716: ("Tel-Jilad Stylus", "stylus"),
    66465: ("That Which Was Taken", "divinity"),
    66466: ("That Which Was Taken", "divinity"),
    66467: ("That Which Was Taken", "divinity"),
    62511: ("Static Orb", "matrix"),
    62952: ("Storage Matrix", "matrix"),
    62953: ("Storage Matrix", "matrix"),
    62954: ("Storage Matrix", "matrix"),
    18001: ("Doubling Cube", "mana"),
    35255: ("Jeweled Amulet", "mana"),
    35256: ("Jeweled Amulet", "mana"),
    66118: ("Terrarion", "mana"),
    66120: ("Terrarion", "mana"),
    66122: ("Terrarion", "mana"),
    49345: ("Planar Gate", "price"),
    61468: ("Sphere of Resistance", "price"),
    41580: ("Memory Crystal", "memory"),
    41581: ("Memory Crystal", "memory"),
    41583: ("Memory Crystal", "memory"),
    16706: ("Deserter's Quarters", "tether"),
    20985: ("Entrancing Lyre", "tether"),
    49273: ("Plague Boiler", "boiler"),
    49274: ("Plague Boiler", "boiler"),
    49275: ("Plague Boiler", "boiler"),
    11215: ("Chimeric Coils", "coils"),
}


def select(row, card):
    entry = _CASES.get(row["id"])
    if entry and entry[0] == row["card"]:
        return entry[1]
    return None
