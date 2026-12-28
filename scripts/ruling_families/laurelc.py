"""Moonveil Regent through Mutational Advantage.

43747 is a joke. 43753 refers to Moria Marauder under Mount Doom.
"""

_CASES = {
    43569: ("Moonveil Regent", "regent"),
    43579: ("Morality Shift", "shift"),
    43604: ("Mordenkainen's Polymorph", "polymorph"),
    43612: ("Mordor Trebuchet", "trebuchet"),
    43629: ("Morgul-Knife Wound", "wound"),
    43659: ("Morkrut Necropod", "necropod"),
    43660: ("Morkrut Necropod", "necropod"),
    43680: ("Mortal Combat", "mortal"),
    43682: ("Mortal Obstinacy", "obstinate"),
    43684: ("Mortarion, Daemon Primarch", "mortarion"),
    43685: ("Mortarion, Daemon Primarch", "mortarion"),
    43693: ("Mortify", "mortify"),
    43695: ("Mortuary", "mortuary"),
    43713: ("Mossbridge Troll", "troll"),
    43727: ("Mosswood Dreadknight // Dread Whispers", "whispers"),
    43746: ("Motion Sickness", "motion"),
    43752: ("Mount Doom", "doom"),
    43755: ("Mount Velus Manticore", "manticore"),
    43774: ("Mouser Mark III", "mouser"),
    43791: ("Mox Opal", "opal"),
    43807: ("Mr. Foxglove", "fox"),
    43808: ("Mr. House, President and CEO", "house"),
    43809: ("Mr. House, President and CEO", "house"),
    43819: ("Mu Yanling, Sky Dancer", "yanling"),
    43855: ("Muddle, the Ever-Changing", "muddle"),
    43859: ("Mudslide", "mudslide"),
    43864: ("Muerra, Trash Tactician", "raccoon"),
    43865: ("Muerra, Trash Tactician", "raccoon"),
    43874: ("Mul Daya Channelers", "channelers"),
    43878: ("Muldrotha, the Gravetide", "muldrotha"),
    43883: ("Muldrotha, the Gravetide", "muldrotha"),
    43891: ("Multiform Wonder", "wonder"),
    43892: ("Multiform Wonder", "wonder"),
    43902: ("Multiple Choice", "multiple"),
    43904: ("Multiple Choice", "multiple"),
    43911: ("Muraganda Petroglyphs", "petroglyphs"),
    43914: ("Muraganda Petroglyphs", "petroglyphs"),
    43922: ("Murasa Pyromancer", "pyromancer"),
    43978: ("Murk Strider", "strider"),
    43980: ("Murk Strider", "strider"),
    43999: ("Muse Vessel", "vessel"),
    44001: ("Muse Vortex", "vortex"),
    44018: ("Musician", "musician"),
    44019: ("Musician", "musician"),
    44021: ("Musician", "musician"),
    44022: ("Muster the Departed", "muster"),
    44031: ("Mutable Explorer", "mutable"),
    44043: ("Mutalith Vortex Beast", "mutalith"),
    44053: ("Mutant's Prey", "prey"),
    44062: ("Mutated Cultist", "cultist"),
    44066: ("Mutational Advantage", "advantage"),
}


def select(row, card):
    name, scenario = _CASES.get(row["id"], (None, None))
    return scenario if name == row["card"] else None
