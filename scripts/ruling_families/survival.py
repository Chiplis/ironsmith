"""Main-phase ordinals, Survival, Saga creatures, Storied, and upkeep triggers."""

_SPECIAL = {}


def _add(k, *ids):
    for i in ids:
        _SPECIAL[i] = k


_add("once", 461, 465)
_add("rip", 54129, 54134)
_add("empty", 31651)
_add("permanent", 54875)
_add("pre", 1834, 6949, 6950)
_add(
    "post",
    5892,
    5893,
    24480,
    24481,
    24482,
    24483,
    44836,
    44837,
    44839,
    44840,
    44841,
    58006,
    58008,
    61514,
    61516,
)
_add("gain", 56607, 60844, 60845)
_add("story", 6229)
_add("mana", 21366, 63780, 63825)
_add("haze", 47915, 47917, 47918, 47919)
_add("echo", 47101)
_add("remora", 44214)
_add("pact", 47702, 47703, 47708, 47709, 63969)
_add("earlier", 15905, 16537, 22802, 44024, 46345, 60381)
_add("etb", 47056)


def select(row, card):
    if row["id"] in _SPECIAL:
        return _SPECIAL[row["id"]]
    t = row["comment"].lower().replace("’", "'")
    if t.startswith("saga creatures have two sections"):
        return "saga"
    if t.startswith(
        (
            "kinship is an ability word",
            "the first two sentences of every kinship ability",
        )
    ):
        return "kinship"
    if t.startswith(
        (
            "survival abilities (and other abilities",
            "if a creature's survival ability triggers",
            "if a creature with a survival ability isn't tapped",
        )
    ):
        return "survival"
    if t.startswith(
        (
            "storied isn't a triggered ability",
            "once you have an enduring story",
            "a single permanent can only count once toward the three legendary",
            "if you control three legendary, saga",
            "if your third legendary, saga",
        )
    ) and "Storied" in card.get("oracle_text", ""):
        return "story"
