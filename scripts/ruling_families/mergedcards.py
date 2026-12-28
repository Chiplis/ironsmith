"""Mutating spells, merged permanents, and the resulting triggers."""
_CASES = {
    "merge": (11783, 21418, 21419, 31863, 39929, 44229, 55174),
    "cost": (8740, 49566),
    "illuna": range(32360, 32365),
    "mind": (42293, 42294, 42296, 42297, 42298),
}
_INDEX = {i: key for key, ids in _CASES.items() for i in ids}


def select(row, card):
    return _INDEX.get(row["id"])
