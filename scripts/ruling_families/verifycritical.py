"""Extra controls for the three highest-priority December regressions."""


def select(row, card):
    return {
        (15883, "Death's Approach"): "switch-controller",
        (28223, "Graf Rats"): "meld-lifecycle",
        (50119, "Primal Surge"): "repeat-boundaries",
    }.get((row["id"], row["card"]))
