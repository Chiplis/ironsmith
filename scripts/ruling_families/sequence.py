_CASES = {
    4382: ('Austere Command', "wipe"),
    54205: ('Rise to Glory', "wipe"),
    3729: ('Arwen Undómiel', "look"),
    10384: ('Celeborn the Wise', "look"),
    16727: ('Desperate Futurescribe', "look"),
    20048: ('Elrond, Master of Healing', "look"),
    20194: ('Elvish Mariner', "look"),
    20834: ('Enhanced Surveillance', "look"),
    24178: ('Flamespeaker Adept', "look"),
    25630: ('Galadriel of Lothlórien', "look"),
    50380: ('Proft, Consulting Detective', "look"),
    19200: ('Eager Construct', "each"),
    36251: ('Kaya, Intangible Slayer', "each"),
    44127: ('Myr Custodian', "each"),
    22141: ('Expressive Iteration', "short"),
    65737: ('Telling Time', "short"),
    1596: ('Alibou, Ancient Witness', "ability"),
    1597: ('Alibou, Ancient Witness', "ability"),
    16172: ('Deeproot Wayfinder', "ability"),
    31655: ('House Guildmage', "ability"),
    38764: ("Lifecrafter's Bestiary", "ability"),
    41367: ("Mayael's Aria", "ability"),
    47032: ("Oracle's Insight", "ability"),
    72811: ('Veteran Guardmouse', "ability"),
    75657: ("Witches' Eye", "ability"),
    42837: ('Mission Briefing', "briefing"),
    42839: ('Mission Briefing', "briefing"),
    10383: ('Celeborn the Wise', "attacking"),
}


def select(row, card):
    name, scenario = _CASES.get(row["id"], (None, None))
    return scenario if row["card"] == name else None
