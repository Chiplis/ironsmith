"""Companion requirements and effects that distinguish commander ownership, control and casting."""

_GROUPS = {
    'guard': {2104, 2107, 5481, 5482, 5483, 29162, 29163},
    'honor': {14065, 14066, 14067},
    'loyal': {39775,39776,39777,39782,39783,39784,39791,39792,39793,39801,39802,39803,39804,39805,39807,39808,58996,58997},
    'return': {12469,12470,12471,12472,12473,12474,44961,44962,44964,54436,54437,54438,55944},
    'free': {15818,15819,16286,16287,23538,23539,24301,24302,46252,46253},
    'vacuum': {38233,38234,38235},
    'god': {27774,27791,27800,32304},
    'count': {12506,12507,35654,35655},
    'study': {12006,62776,62777},
    'myth': {44257,44258,44259},
}
_MANA = {
    '3w': [1447,1448,1451], '2r': [35149,35150,35153], '3g': [35840,35843,35846],
    '3u': [55763,55765,55770], '4b': [64953,64958,64961], '3b': [75317],
    '3r':[75322], '2w':[75325], '4g':[75334], '5u':[75342],
}
_CAST = {44110:'5www',44112:'7rrr',44113:'6ggg',44114:'5bbb',44115:'7uuu',48651:'3bbbb',32716:'8bbgg',35161:'2r',35333:'1rwb'}


def select(row, card):
    i, text = row['id'], row['comment'].lower()
    if text.startswith('you may have one companion in the commander variant.') and 'including your commander' in text:
        return 'deck'
    if i == 35102 and 'companion ability compares' in text:
        return 'symbols'
    if 'commander' in text:
        if i in _CAST:
            return 'cast:' + _CAST[i]
        for cost, ids in _MANA.items():
            if i in ids:
                return 'will:' + cost
        for key, ids in _GROUPS.items():
            if i in ids:
                return key
