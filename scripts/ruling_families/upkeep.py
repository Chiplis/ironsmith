"""Checks at upkeep/end-step boundaries and payments when those triggers resolve."""

import re

_IDS = {}


def _add(key, *ids):
    for i in ids:
        _IDS[i] = key


_add("gain:4", 2372, 64864, 72029)
_add("gain:3", 28766, 29426, 32893, 59294, 66982)
_add("gain:1", 38054, 39936, 53443, 62093, 62328, 62390, 68830, 75620)
_add("death", 15953, 23122, 38977, 38984, 55437, 64969, 70281)
_add("monarch", 25987, 36346, 51193, 59859, 68274)
_add("skip", 21028, 21029, 26680, 47916)
_add("untap", 8641)
_add("choice", 22874)
_add("power", 31836, 12382, 25454, 18764, 22225, 64181)
_add("population", 6389, 29816, 30521, 38976, 40959, 53665, 43679)
_add("visitor", 4055, 4057)
_add(
    "case",
    9971,
    9972,
    9981,
    9982,
    10019,
    10020,
    10029,
    10030,
    10073,
    10074,
    10077,
    10078,
    10091,
    10092,
    10100,
    10101,
)
_add("echo:discard", 51707, 51708)
_add("inspired-no-cost", 47179, 47730, 57824, 59458, 61522)
_add("unicorn", 53689, 53690)


def select(row, card):
    i = row["id"]
    if i in _IDS:
        return _IDS[i]
    r = row["comment"].lower().replace("’", "'")
    t = card.get("oracle_text", "")
    if (
        r.startswith("if it's neither day nor night, and a creature with daybound")
        and card.get("layout") == "transform"
    ):
        return "day"
    if r.startswith("paying cumulative upkeep is always optional"):
        m = re.search(r"^Cumulative upkeep ((?:\{[WUBRG0-9]+\})+)", t, re.M)
        if m:
            return "age:" + m[1]
        if "Cumulative upkeep—Pay 1 life" in t:
            return "age:life"
        return "age:action"
    if r.startswith(
        (
            "paying for echo is always optional",
            "your permanent's echo ability will trigger",
        )
    ):
        m = re.search(r"^Echo ((?:\{[WUBRG0-9]+\})+)", t, re.M)
        if m:
            return "echo:" + m[1]
    if r.startswith("if the inspired ability includes an optional cost"):
        m = re.search(r"you may pay ((?:\{[WUBRG0-9]+\})+)", t)
        if m:
            return "inspired:" + m[1]
    if r.startswith("adding a counter is optional. if you forget"):
        return "optional"
    if r.startswith(
        "whether or not it is tapped is checked at the beginning of upkeep"
    ):
        return "storage"
    if r.startswith(
        "the triggered ability that lets its controller draw a card triggers when it dies"
    ):
        m = re.search(r"^Blitz ((?:\{[WUBRG0-9]+\})+)", t, re.M)
        if m:
            return "blitz:" + m[1]
