"""Loyalty activation, timing, resolution, granted abilities, and emblems."""
ROWS = {
    "Ajani Steadfast": (1293, 1294, 1296, 1297),
    "Ajani, Nacatl Pariah // Ajani, Nacatl Avenger": (1332, 1336, 1338, 1341, 1344, 1345, 1346),
    "Ajani, Strength of the Pride": (1361,),
    "Chandra Ablaze": (10747, 10749, 10752),
    "Chandra, Awakened Inferno": (10785, 10787, 10791),
    "Chandra, Fire Artisan": (10801, 10803, 10804),
    "Chandra, Pyromaster": (10859, 10863),
    "Comet, Stellar Pup": (12457, 12461, 12462, 12464),
    "Dack Fayden": (15067, 15068, 15069),
    "Grist, the Hunger Tide": (28928, 28929, 28930, 28932),
    "Jace, Architect of Thought": (34774, 34776, 34777, 34778, 34779, 34780, 34781),
    "Jace, Mirror Mage": (34794,),
    "Kiora, the Crashing Wave": range(36955,36960),
    "Nicol Bolas, Dragon-God": (45153, 45154, 45156, 45158, 45159, 45160),
    "Rowan Kenrith": (55015, 55020, 55021, 55023, 55024),
    "Sarkhan the Mad": (56141, 56142, 56144, 56145, 56146, 56147),
    "Will Kenrith": (75303, 75307, 75309, 75310),
}


def select(row, card):
    name = row["card"]
    if row["id"] in ROWS.get(name, ()):
        return name.split(",")[0].lower().replace(" ", "-")
