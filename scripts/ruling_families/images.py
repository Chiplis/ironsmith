"""Copy exceptions, combat comparisons and spells copied on the stack."""
_CASES = {
    "artistry": (55631, 55635, 55636, 55637, 55638),
    "saw": (56423, 56425, 56426, 56427, 56428),
    "stealer": range(58188, 58193),
    "receipt": (18793, 18816, 53609, 53687),
    "untargeted": (18790, 21949, 34706, 38255, 40030, 50994, 52835),
    "disappear": (8901, 12527, 17544),
    "original": (4987, 42120, 64501),
}
_INDEX = {i: key for key, ids in _CASES.items() for i in ids}


def select(row, card):
    return _INDEX.get(row["id"])
