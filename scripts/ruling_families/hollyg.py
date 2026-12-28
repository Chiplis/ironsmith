"""Henzie through Horizon Chimera."""

_CASES = {
    30586: ('Henzie "Toolbox" Torre', "hoard"),
    31217: ("Hoarding Dragon", "hoard"),
    31219: ("Hoarding Dragon", "hoard"),
    31240: ("Hobgoblin Bandit Lord", "hoard"),
    31252: ("Hog-Monkey", "hoard"),
    31265: ("Hold for Questioning", "hoard"),
    31266: ("Hold for Questioning", "hoard"),
    31294: ("Hollow Specter", "hoard"),
    31295: ("Hollow Specter", "hoard"),
    31302: ("Hollowborn Barghest", "hollow"),
    31306: ("Hollowhenge Spirit", "hollow"),
    31311: ("Holo-Engineer", "hollow"),
    31317: ("Homarid Warrior", "hollow"),
    31336: ("Homing Sliver", "hollow"),
    31344: ("Homura, Human Ascendant // Homura's Essence", "hollow"),
    31347: ("Honest Work", "hollow"),
    31399: ("Hooded Blightfang", "horde"),
    31419: ("Hoofprints of the Stag", "horde"),
    31453: ("Horde Ambusher", "horde"),
    31460: ("Horde of Notions", "horde"),
    31462: ("Hordewing Skaab", "horde"),
    31463: ("Horizon Chimera", "horde"),
}


def select(row, card):
    test = _CASES.get(row["id"])
    if test and test[0] == row["card"]:
        return test[1]
