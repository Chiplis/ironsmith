"""Two-Headed Giant checks. Resolution scenarios start at the specified
printed ability, after costs, trigger conditions and choices to activate."""

import re

# Snapshot ordinal, route to the printed spell/ability and expected *team*
# life changes. 't'/'a' are first trigger/activation, uppercase means last.
_RULES = {}


def _add(key, *ids):
    for i in ids:
        assert i not in _RULES
        _RULES[i] = key


_add(
    "t:1:-2",
    4670,
    7838,
    10246,
    14179,
    31400,
    32313,
    37245,
    45208,
    53364,
    55934,
    61771,
    73087,
    74668,
    75002,
)
_add("T:1:-2", 5486, 46189)
_add(
    "t:0:-2",
    13352,
    15085,
    18357,
    19810,
    21074,
    23923,
    27276,
    27598,
    27817,
    42725,
    49502,
    52614,
    60141,
    61853,
    64940,
)
_add("T:0:-2", 19666, 24768, 49272)
_add("t:0:-4", 26468, 29412, 32935, 62962, 65441, 70204)
_add("t:2:-4", 10594, 28347, 45678, 57811, 72088)
_add("a:0:-2", 6965, 8633, 38930, 55628, 56160, 67740, 71532, 74812)
_add("a:0:-4", 9268, 10855, 20310, 30146, 51993)
_add("a:0:-6", 10825, 38347)
_add("a:1:-2", 7831, 37943, 72075)
_add("a:2:-4", 72081)
_add("A:0:-20", 7617)
_add("a:6:-6", 28076)
_add("t:0:-6", 29659)
_add("a:0:0", 10790)
_add("t:0:20", 3428)
_add("t:8:8", 10505)
_add("t:10:10", 29833)
_add("s:3:-6", 13981)
_add("s:4:-8", 76919)
_add("s:1:-2", 72949)
_add("a:-2:-2", 61254)
_add("a:-4:-4", 59599)
_add("t:-2:-2", 61217, 63072)
_add("T:0:-8", 56155)
_add("t:0:-6", 32894)
_add("a:0:-4", 6844)
_add("t:0:-4", 67434, 68285)
_add("t:2:-4", 55951)
_add("a:2:-4", 66364)
_add("s:0:-4", 29081)
_add("t:1:-2", 40495)
_add("A:0:-10", 39863)
_add("third", 17181)
_add("half", 25061)
_add("threshold", 2328, 7039, 15894, 31353, 57782, 70288)
_add("alone", 7732, 7737, 34841, 39797, 43127, 51581, 59050, 70004, 75766)
_add(
    "upkeep",
    4641,
    10436,
    10952,
    12648,
    14008,
    18133,
    40317,
    42052,
    63990,
    68693,
    69591,
    72695,
    76010,
)
_add("each-upkeep", 9448, 17887, 54706)
_add("opposing-upkeep", 15541, 30501, 58209, 58421)
_add("gain", 52858, 53399, 39452)
_add("target", 40265, 60835, 69181)
_add("reset", 24839, 46549, 53355)
_add("threshold-upkeep", 44671)
_add("team-loss", 15433, 30607, 49424)


def select(row, card):
    r = row["comment"].lower().replace("’", "'")
    if not re.search(r"two.headed giant|shared team turns", r):
        return None
    if "the inherent triggered ability associated with rad counters" in r:
        return "shared:rad"
    if (
        "if both players on a team deal combat damage to the player that has the initiative"
        in r
    ):
        return "shared:initiative"
    if "your exalted abilities will trigger" in r:
        return "exalted"
    if "dethrone will trigger if" in r:
        return "shared:dethrone" if row["card"] == "Dack's Duplicate" else "dethrone"
    if "gaining control of a player causes you to gain control" in r:
        return "shared:control"
    if row["card"] == "Bad Deal":
        return "s:-4:-4"
    if row["card"] == "Felidar Sovereign":
        return "threshold-upkeep"
    if row["card"] == "Angelic Accord":
        return "gain"
    return _RULES.get(row["id"])
