def select(row, card):
    n = row["card"]
    t = row["comment"].lower().replace("’", "'")
    if n in ("Groundswell", "Mysteries of the Deep", "Rest for the Weary", "Searing Blaze", "Tomb Hex") and t.startswith((
        "having more than one land enter the battlefield under", "once the spell resolves, having a land enter",
        "the effect of this spell's landfall ability replaces", "the landfall ability checks for an action",
        "whether you had a land enter the battlefield")):
        return "landfall"
    if n.endswith(" Guildgate") and t.startswith("the subtype gate has no special rules significance"):
        return "gate"
    if n == "Hold the Gates" and "vigilance" in t:
        return "gate"
    if n in ("Crackling Perimeter", "Gateway Shade") and "tap an untapped gate" in t:
        return "tap"
    if n == "Field of the Dead" and row["id"] in (23504, 23505, 23506):
        return "field"
    if n in ("Armored Ascension", "Quag Sickness", "Earth Servant") and t.startswith((
        "the ability cares about lands", "this ability counts the number", "this bonus is not fixed")):
        return "count"
    if n.startswith("Staff of the ") and n.endswith(" Magus") and t.startswith((
        "each of these artifacts cares", "most nonbasic lands don't have basic land types")):
        return "staff"
    if n in ("Sand Silos", "Icatian Store", "Bottomless Vault", "Dwarven Hold", "Hollow Trees") and t.startswith((
        "counters are not lost if the land", "if the land is tapped by some external")):
        return "storage"
    if n in ("Crosis's Catacombs", "Darigaaz's Caldera", "Dromar's Cavern", "Rith's Grove", "Treva's Ruins"):
        if t.startswith("this land is of type"):
            return "lair"
        if t.startswith("if you don't want to unsummon"):
            return "float"
    if n in ("Urza's Mine", "Urza's Power Plant", "Urza's Tower", "Planar Nexus") and t.startswith((
        "the ability checks for land types", "if you have at least one of each", "since planar nexus has the subtypes")):
        return "tron"
    if n in ("Leyline of the Guildpact", "Dryad of the Ilysian Grove", "Prismatic Omen") and t.startswith((
        "each land you control will have", "giving a land")):
        return "prismatic"
    if n in ("Urborg, Tomb of Yawgmoth", "Yavimaya, Cradle of Growth") and row["id"] in (71755, 71756, 71757, 76365, 76366, 76367):
        return "global"
    if n == "Urborg, Tomb of Yawgmoth" and "magus of the moon" in t:
        return "order"
    if n in ("Blood Sun", "Blood Moon", "Harbinger of the Seas", "Magus of the Moon"):
        if "ability that triggers" in t:
            return "trigger"
        if "enter the battlefield tapped" in t:
            return "tapped"
        if "names or supertypes" in t or t.startswith("nonbasic lands"):
            return "replace"
        if "loses its abilities" in t:
            return "blank"
