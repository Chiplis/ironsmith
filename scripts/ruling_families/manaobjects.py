"""Mana storage, spending permissions, and immediate versus stacked mana."""
_GROUPS = {
    'activate': {1537, 7548, 12146, 12476, 18000, 41902, 45951, 46023, 55453, 62372, 65392},
    'trigger': {4844, 5228, 28988, 38135, 47495},
    'landfall': {15122, 39707, 39708, 45549, 46714},
    'enter': {3324, 51383},
    'untap': {28706, 38530, 49723, 56916},
    'sphere': {11361},
    'rites': {14389},
    'level': {35447},
    'grant': {20605, 27084, 41132, 51735, 58301, 61173},
}


def select(row, card):
    i, text = row["id"], row["comment"].lower()
    if row["card"] == "Ice Cauldron" and 32061 <= i <= 32074:
        return 'cauldron'
    if row["card"] == "Celestial Dawn" and i in {10420, 10421, 10423, 10424, 10426, 10427, 10429, 10430, 10431}:
        return 'dawn'
    if i == 73491 and row['card'] == 'Vizier of the Menagerie':
        return 'vizier'
    if 'mana abilit' in text:
        for mode, ids in _GROUPS.items():
            if i in ids:
                return mode
