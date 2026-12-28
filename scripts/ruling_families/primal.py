"""Primal Surge repeats, optional moves and entry-trigger sequencing."""


def select(row, card):
    if row["card"] != "Primal Surge":
        return
    for prefix, scenario in (
        ("If putting any of those permanent cards onto the battlefield", "triggers"),
        ("If you exile a permanent card that you", "decline"),
        ("Repeating the process includes", "repeat"),
    ):
        if row["comment"].startswith(prefix):
            return scenario
