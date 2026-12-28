"""Direct phase transitions, untap restrictions, and face state interactions."""

_CASES = {
    "quiet": (1704, 2389, 22257, 25327, 36992, 48878, 49716, 63663),
    "watch": (21107, 21258, 36870, 58586, 58587, 65584, 67613),
    "hold": (17268, 17269, 17271, 23403, 47364, 67240, 67246, 67355, 67356),
    "phase": (6931, 6934, 11776, 17264, 17598, 23398, 31575, 31577, 31578,
              31580, 31581, 31582, 35772, 35775, 40844, 53159, 53162, 65665,
              65680, 70614, 70618),
    "transform": (20144, 26100, 26101, 44829, 73829),
    "hidden": (24977, 24978, 27334, 27335, 42913),
}
_IDS = {i: group for group, ids in _CASES.items() for i in ids}


def select(row, card):
    return _IDS.get(row["id"])
