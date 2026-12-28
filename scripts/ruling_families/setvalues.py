"""Changes to power and toughness over successive resolutions."""
_GROUPS = {
    "switch": (183, 19144, 48668, 69470),
    "forms": (21796,21797,21798,23654,23655,23656,23657,23658,23659,23660,23661,
              36486,36487,36488,66015,66016,66017,66018,74248,74249,74250,74251),
    "feathers": range(4551,4556),
    "skin": range(59579,59585),
    "snapshot": (19727,19728,22226,22227,22229,22230,65294,65295,65296),
    "layers": (2352,2353,4634,4635,6374,24295,31941,31942,32280,32281,
               34261,37681,37682,41251,41252,41253,48387,48669,74085),
}
_IDS = {i: group for group, ids in _GROUPS.items() for i in ids}


def select(row, card):
    return _IDS.get(row["id"])
