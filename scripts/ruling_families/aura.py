"""Attachments, illegal targets, control changes and Aura entry choices."""
import re

_CASES = {
    "illegal": {793,2152,2403,3926,4235,6491,9931,9935,9938,9942,9947,11346,15353,16507,17570,18151,22506,22576,22891,24073,24435,26617,26786,26800,27092,27221,28819,34386,36531,37234,37630,38889,39144,40736,45072,45975,49142,51937,52366,54989,55184,55186,55188,55204,55206,56772,57308,57868,58493,59993,62173,71307,72697,75523,75809,76903},
    "cartouche": {9934,9937,9940,9946},
    "equipment": {8216,8217,8218,11799,11800,25622,25623,25624,34246,35019,35020,35021,41310,41311,42217,42218,42968,42969,42970,49201,51283,52185,52187,52999,53000,54927,56548,56549,58598,59781,59782,71882,71883},
    "tribal": {11851,11853,17637,17639,46285,46287,67884,67886,72832,72834},
    "move": {9763,28236,28238,28242,28243,62817,62819},
    "exile": {16,5119,10617,19223,39045,40557,49703,49855,57090,63095,75026},
    "return": {3241,8835,9344,19540,19541,19604,24414,26231,26233,26235,26237,46958,52758,54206},
    "modified": {39121,15650},
    "retarget": {4274,8301,12157},
}


def select(row, card):
    n = row["card"]
    t = row["comment"].lower().replace("’", "'").replace(n.lower(), "~")
    for kind, ids in _CASES.items():
        if int(row["id"]) in ids:
            return kind
    if t.startswith(("each of the curses can be attached to any player", "a curse spell targets the player it will enchant")):
        return "curse"
    if t.startswith("runes can target and be attached to any permanent"):
        return "vehicle"
    if t.startswith(("if the enchanted creature leaves the battlefield, the aura stops being", "similarly, if you cast an aura spell with bestow", "you still control the aura, even if it's enchanting")):
        return "bestow"
    if "Aura" in card.get("type_line","") and t.startswith(("if the enchanted creature gains an ability after ~ becomes attached", "if the affected creature gains an ability after ~ becomes attached")):
        return "later"
    if "Aura" in card.get("type_line","") and t.startswith("because damage remains marked on a creature") and "becomes attached" in t:
        m = re.search(r"\d+/(\d+)", card.get("oracle_text",""))
        if m:
            return "damage:" + m[1]
