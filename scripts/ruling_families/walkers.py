"""Animation, loyalty and attack requirements tied to specific planeswalkers."""
def select(row, card):
    name, idx = row["card"], row["id"]
    keys = {
        "Gideon Jura": {26700:"combats",26701:"unable",26702:"late",26706:"absent",26708:"block"},
        "Gideon Blackblade": {26695:"counters",26696:"detach",26697:"strip"},
        "Gideon of the Trials": {26710:"source"},
        "Gideon, Champion of Justice": {26750:"fixed",26754:"illegal",26755:"block",26756:"loyalty"},
        "Gideon, Martial Paragon": {26758:"untap",26763:"snapshot"},
        "Gideon, the Oathsworn": {26764:"company",26765:"attack",26769:"ultimate"},
        "Kytheon, Hero of Akros // Gideon, Battle-Forged": {37790:"unable",37793:"absent",37799:"block"},
        "Ajani, Strength of the Pride": {1356:"count"},
        "Ajani, the Greathearted": {1367:"both"},
        "Sarkhan the Masterless": {56148:"delay",56149:"dragon"},
        "Sparkshaper Visionary": {61205:"delay",61206:"bird"},
        "Spark Rupture": {61191:"rupture",61192:"zero",61194:"variable"},
        "Rising Populace": {54240:"dies"},
        "Cruel Celebrant": {14178:"dies"},
        "Gideon's Battle Cry": {26720:"search"},
        "Gideon's Company": {26725:"no_activation"},
    }
    if name in keys and idx in keys[name]:
        return keys[name][idx]
    if name not in keys and name != "Gideon, Ally of Zendikar":
        return None
    if "Gideon" in row["comment"]:
        if idx in (26703,26711,26746,26751,26759,26766,37791):
            return "types"
        if idx in (26704,26712,26747,26752,26760,26767,37792):
            return "entry"
        if idx in (26705,26713,26748,26753,26761,26768):
            return "sick"
        if idx in (26698,26707,26715,26749,26757,26762,26770,37796):
            return "damage"
    return None
