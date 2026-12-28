"""Stack, payment, and announcement timing cases."""
CASES = {
    27854: ("Gogo, Master of Mimicry", "linked"),
    27858: ("Gogo, Master of Mimicry", "activation"),
    28477: ("Graveyard Shift", "payment"),
    28841: ("Grimoire Thief", "split"),
    28870: ("Grip of Chaos", "reselect"),
    29443: ("Gwenom, Remorseless", "visibility"),
}


def select(row, card):
    match = CASES.get(int(row["id"]))
    if match and match[0] == row["card"]:
        return match[1]
