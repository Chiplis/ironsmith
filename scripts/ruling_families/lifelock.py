"""Snapshot-specific life total, protection and phasing cases."""

CASES = {
    "trigger": (24234, 49427),
    "replace_draw": (24235, 48428, 49428, 65596, 65626),
    "replace_gain": (24236, 48429, 49429, 65597, 65627),
    "cost": (24237, 48431, 49430, 49436, 65599, 65612, 65629, 65641),
    "set": (24238, 48427, 49431, 65603, 65633),
    "exchange": (24239, 49432, 65602, 65632),
    "commander": (24240, 49433),
    "ordinary": (24241, 48430, 49435, 65610, 65640),
    "lifelink": (24242, 49434),
    "player": (48421, 65598, 65628, 67304, 67477),
    "protect": (48422, 65600, 65630, 67305, 67478),
    "attack": (48434, 65606, 65636, 67306, 67480),
    "bypass": (48437, 65609, 65639, 67307, 67479),
    "permanent": (48411, 65589, 65619),
    "untap": (48413, 65591, 65621),
    "choice": (48416,),
    "attachments": (48418, 65595, 65625),
    "early": (47369, 47398),
    "empty": (47399,),
    "animated": (47397,),
    "equip": (54529,),
    "binding": (61214,),
    "hekma": (50545, 50546),
    "payment": (284, 36040, 38633),
}
ROUTES = {
    "Clever Concealment": "spell", "Divine Smite": "enemy",
    "Galadriel's Dismissal": "spell", "March of Swirling Mist": "spell",
    "Slip Out the Back": "spell", "Talon Gates of Madara": "trigger",
    "Guardian of Faith": "trigger", "Oubliette": "trigger",
    "The Moment": "act", "The Pandorica": "act", "Robe of Stars": "robe",
    "Teferi, Master of Time": "master", "Teferi, Timeless Voyager": "voyager",
    "Teferi's Protection": "all", "Teferi's Reproach": "all", "Perch Protection": "all",
    "Out of Time": "mass", "The Phasing of Zhalfir": "trigger",
    "U.S.S. Defiant, Mirror Migrant": "trigger",
}


def select(row, card):
    for key, ids in CASES.items():
        if row["id"] in ids:
            return key
    route = ROUTES.get(row["card"])
    if not route:
        return
    text = row["comment"].lower().replace("’", "'").replace("“", '"').replace("”", '"')
    if text.startswith('any continuous effects with a "for as long as" duration') and "phased-out objects" in text:
        return "expire:" + route
    if text.startswith('any one-shot effects that are waiting "until [this] leaves the battlefield,'):
        return "linked:" + route
    if row["id"] in (29216, 40841, 48426, 54528, 65604, 65634, 65669, 65684):
        return "borrow:" + route
