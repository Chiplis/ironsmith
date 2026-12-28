"""Delayed offers, turn boundaries, skipping, and regeneration."""

import re


def select(row, card):
    r = row["comment"].lower()
    name = row["card"]
    if name != "Taigam, Ojutai Master":
        if r.startswith(
            "at the beginning of your upkeep, all delayed triggered abilities created by rebound"
        ):
            return "order"
        if (
            r.startswith("if you are unable to cast a card from exile this way")
            and "stifle" in r
        ):
            return "stifle"
    if r.startswith("paradigm creates a delayed triggered ability"):
        return "decline"
    if r.startswith("once a spell with paradigm has resolved"):
        return "remove"
    m = re.search(
        r"^Impending (\d+)—((?:\{[0-9WUBRG]+\})+)", card.get("oracle_text", ""), re.M
    )
    if m:
        for k, start in [
            ("clock", '"impending n'),
            ("copy", "if an object enters as a copy"),
            ("timing", "if you choose to pay the impending cost of"),
            ("counter", "if you choose to pay the impending cost rather"),
        ]:
            if r.startswith(start):
                return f"{k}:{m[1]}:{m[2]}"
    if name == "Lighthouse Chronologist" and "level 7" in r:
        return "sequence"
    if (
        name in ("Gerrard's Hourglass Pendant", "Stranglehold", "Trouble in Pairs")
        and "extra turn" in r
    ):
        return "skip"
    if r.startswith("ending the turn this way means") or (
        "next end step" in r and "because the end step is skipped" in r
    ):
        return "end"
    if r.startswith(
        "if the permanent that returns to the battlefield has any abilities that trigger at the beginning of the end step"
    ):
        return "blink"
    if name in (
        "Cudgel Troll",
        "Trollhide",
        "Servant of Tymaret",
        "Skithiryx, the Blight Dragon",
        "Gore Vassal",
        "Loxodon Hierarch",
        "Dark Dabbling",
        "Debt of Loyalty",
        "Spiny Starfish",
        "Reknit",
    ) and row["id"] in (
        14472,
        14473,
        14474,
        69874,
        69875,
        69876,
        69877,
        57822,
        59604,
        28102,
        28103,
        39754,
        15344,
        15959,
        61700,
        61701,
        52957,
    ):
        return "regen"
