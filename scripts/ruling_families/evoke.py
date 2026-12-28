"""Evoke choices, response windows, recruit, and recognition of triggers."""

import re

_COUNTER = {12917, 17258, 20331, 39725, 53266, 61585, 65178, 73638}
_ETB = {
    2531,
    6236,
    11182,
    16381,
    17934,
    19441,
    31907,
    36154,
    61926,
    68877,
    69225,
    70318,
    73209,
    75741,
}
_TARGET = {
    1816,
    5533,
    7776,
    9245,
    27495,
    27951,
    27953,
    28164,
    44153,
    48265,
    57153,
    58195,
    59687,
    65569,
    65572,
    66019,
    74259,
}
_CAST = {
    2336,
    6966,
    8648,
    10634,
    10636,
    16170,
    16467,
    18169,
    19515,
    2391,
    25897,
    27044,
    27811,
    30320,
    30724,
    30725,
    40234,
    42342,
    43174,
    45118,
    45595,
    47740,
    47741,
    49559,
    60702,
    71533,
    74959,
    76037,
}


def select(row, card):
    i = row["id"]
    if i in (3555, 32616, 73964):
        return "sacrifice_later"
    r = row["comment"].lower().replace("’", "'")
    text = card.get("oracle_text", "")
    if "evoke" in r and re.search(r"^Evoke[ —]", text, re.M):
        if r.startswith("to determine the total cost"):
            return "quote"
        if r.startswith(
            ("if you pay the evoke cost", "if you cast this card for its evoke cost")
        ):
            mode = "order"
        elif r.startswith(
            (
                "if you're casting a spell \"without paying",
                "evoke is an alternative cost",
            )
        ):
            mode = "free"
        elif r.startswith("whether evoke's sacrifice"):
            mode = "reduced"
        elif r.startswith("evoke doesn't change the timing"):
            mode = "timing"
        elif r.startswith("if a creature spell cast with evoke changes"):
            mode = "control"
        elif r.startswith(
            (
                "when you cast a spell by paying its evoke",
                "if a creature with evoke enters",
                "the ability that causes you to sacrifice an evoked",
            )
        ):
            mode = "sacrifice"
        else:
            return None
        price = re.search(r"^Evoke ((?:\{[WUBRG0-9/]+\})+)", text, re.M)
        cost = re.sub(r"/[WUBRG]", "", price[1]) if price else "pitch"
        return mode + ":" + cost
    if r.startswith("once a spell or ability that causes you to recruit"):
        return "recruit"
    if r.startswith("triggered abilities use the word"):
        if i in _ETB:
            return "entry"
        if i in _COUNTER:
            return "counter"
        return "shared:recognize"
    if r.startswith("if you counter a delayed triggered ability that trigger"):
        return (
            "delayed" if i in (17257, 20329, 53264, 65176, 73637) else "shared:delayed"
        )
    if r.startswith("valiant abilities will resolve") or i in _TARGET:
        return "target"
    if i in _CAST:
        return "cast"
    if r.startswith("the wizard token's ability resolves before the spell"):
        return "wizard" if i == 44167 else "shared:wizard"
