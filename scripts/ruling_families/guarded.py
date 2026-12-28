"""Source-sensitive targeting and loss of legality in the frozen ruling corpus."""
_GROUPS = {
    "display": range(17385, 17390),
    "mask": range(32559, 32564),
    "shield": [194, 13585, 21026, 29160, 31785, 29590, 29592, 29594, 52546],
    "illegal": [3427, 7316, 12543, 13853, 34829, 47656, 54244, 64462, 65427, 70833, 73506, 76410],
    "grave": [269, 1114, 4104, 11451, 16978, 28389, 40727, 48996],
    "timing": [18709, 35923, 35924, 47862, 47863, 35930, 36244, 60372, 66906],
    "zones": [2459, 9085, 9909, 14587, 36934, 56967, 56968, 59891, 69027],
}
_MAP = {i: key for key, ids in _GROUPS.items() for i in ids}


def select(row, card):
    return _MAP.get(row["id"])
