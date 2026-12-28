"""Pip counting, devotion transitions and the distinction between cost and payment."""
import re

VIVID = {
    "Bloom Tender": "mana", "Explosive Prodigy": "damage",
    "Kithkeeper": "tokens", "Luminollusk": "life", "Rime Chill": "cost",
    "Shimmercreep": "drain", "Shinestriker": "draw", "Squawkroaster": "power",
    "Wildvine Pummeler": "cost", "Prismabasher": "pump", "Glister Bairn": "pump",
}
CHROMA = {"Heartlash Cinder", "Outrage Shaman", "Springjack Shepherd", "Light from Within",
          "Primalcrux", "Umbra Stalker", "Sanity Grinding", "Phosphorescent Feast"}
GODS = {"counters put on ": "counters", "is attacking or blocking": "combat",
        "stops being a creature, it loses": "type", "to lose all abilities": "lose",
        "abilities function as long as": "abilities"}


def select(row, card):
    n = row["card"]
    r = row["comment"].replace("’", "'").lower()
    if n in VIVID and r.startswith("the colors are white, blue, black, red, and green. colorless"):
        return "vivid:" + VIVID[n]
    if n in ("Karametra, God of Harvests", "Xenagos, God of Revels"):
        for text, mode in GODS.items():
            if text in r:
                return f"god:{mode}:G:5"
        if r.startswith("the type-changing ability that can make"):
            return "outside"
    if n == "Altar of the Pantheon" and r.startswith(("if altar of the pantheon loses", "your devotion to two colors")):
        return "altar"
    if n in CHROMA and r.startswith(("chroma abilities", "the effect counts the mana symbols",
                                    "this will count the number of symbols", "this is a characteristic-defining ability",
                                    "if there are fewer than ten cards", "light from within affects each")):
        return "chroma"
    if n in ("Nylea's Huntmaster", "Threnody Singer", "Blight-Breath Catoblepas", "Aspect of Hydra", "Klothys's Design") and r.startswith(("the value of x is", "klothys's design affects only")):
        return "devotion"
    if n == "Master of Waves" and r.startswith(("use your devotion", "barring other effects", "if master of waves leaves")):
        return "waves"
    if re.fullmatch(r"(?:\{2/[WUBRG]\})+", card.get("mana_cost", "")) and "monocolored hybrid" in r:
        if r.startswith(("a card with a monocolored", "a card with monocolored")):
            return "receipt"
        if r.startswith("if a cost includes more than one"):
            return "price"
        if r.startswith("if an effect reduces the cost"):
            return "reduce"
    if n in ("Lobber Crew", "Soldier of the Pantheon", "Pyroconvergence", "Quirion Dryad") and r.startswith(("most hybrid spells", "the hybrid spells", "you'll untap lobber crew", "if you cast a spell that's more than one color")):
        return "multicolor"
    if n == "Transguild Courier" and r.startswith(("transguild courier appears", "this card is white")):
        return "courier"
    if n == "Civic Saber" and r.startswith(("civic saber's bonus", "if the equipped creature becomes")):
        return "saber"
    if n == "Conqueror's Flail" and r.startswith(("the first ability", "the five colors")):
        return "flail"
    if n == "Faeburrow Elder" and r.startswith("faeburrow elder's middle ability"):
        return "elder"
    if n == "Lux Artillery" and r.startswith("if the artifact creature already has sunburst"):
        return "sunburst"
    if n == "Solar Array" and r.startswith(("if a spell has multiple instances of sunburst", "the five colors are white")):
        return "sunburst"
