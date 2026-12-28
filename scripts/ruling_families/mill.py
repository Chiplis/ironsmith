"""Library boundaries, ordered graveyards and graveyard quantity checks."""
_IDS = {
    "hand": [6, 60005, 63306, 51775, 15340, 24684],
    "etb-hand": [12128, 57009, 69310],
    "optional": [2570, 15091, 15923, 18756, 38047, 42398, 60724, 63715],
    "mill": [3535],
    "draw": [69030, 71226],
    "threshold": [6347, 17593, 18457, 44191, 44232, 45938, 72982, 74823],
    "eight": [6547, 60532, 67806],
    "upkeep": [26692, 40682, 46280, 60963, 69046, 69129],
    "mastery": [15375, 23589, 44739, 52189, 71400],
    "drain": [42221],
    "old": [2571],
    "dream": [18471, 18472, 18474],
    "catcher": [13238],
    "sequence": [15822, 19327, 21032, 49083, 59394, 62470, 67946, 67948],
    "reanimate": [11062, 12840, 12841, 12850],
}
_CASES = {i: key for key, ids in _IDS.items() for i in ids}


def select(row, card):
    t = row["comment"].lower().replace("’", "'").replace("“", '"').replace("”", '"')
    if t.startswith("the cards are milled all at once, which means abilities that trigger"):
        return "rad"
    if t.startswith("if an effect or rule puts two or more cards into the same graveyard at the same time"):
        return "batch"
    if t.startswith("players may not rearrange the cards in their graveyards"):
        return "preserve"
    if t.startswith('the "top" card of your graveyard is the card that was put there most recently'):
        return "top"
    if t.startswith("say you're the owner of both a permanent and an aura"):
        return "shared:aura"
    if t.startswith("the last thing that happens to a resolving instant or sorcery spell is") and "wrath of god" in t:
        return "shared:wrath"
    return _CASES.get(row["id"])
