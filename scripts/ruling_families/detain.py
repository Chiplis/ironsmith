"""Detain, airbend, stun, tapping and combat membership."""


def select(row, card):
    t = row["comment"].translate(str.maketrans("’“”", "'\"\""))
    name = row["card"]
    if t.startswith("Tapping an artifact won't cause its abilities to stop applying"):
        return "improvise"
    if "detained" in t:
        if t.startswith("If a noncreature permanent is detained"):
            if name in {"Archon of the Triumvirate", "Lavinia of the Tenth",
                        "Lyev Skyknight", "New Prahv Guildmage"}:
                return "animate"
            return "shared:animate"
        if t.startswith("Activated abilities include a colon"):
            return "activate"
        if t.startswith("If a permanent's activated ability is on the stack"):
            return "pending"
        if t.startswith("The static abilities of a detained permanent"):
            return "passive"
        if t.startswith("If a creature is already attacking or blocking"):
            return "combat"
        if name == "Archon of the Triumvirate" and t.startswith("The nonland permanents"):
            return "blocking"
    if name in {"Aang, Airbending Master", "Aang, Swift Savior // Aang and La, Ocean's Fury",
                "Aang, the Last Airbender", "Airbender Ascension", "Airbender's Reversal",
                "Airbending Lesson", "Appa, Loyal Sky Bison", "Appa, Steadfast Guardian",
                "Glider Staff", "Whirlwind Technique"}:
        if t.startswith("To airbend one or more"):
            return "airbend"
        if t.startswith("If the spell you cast has {X} in its mana cost, you must choose 0"):
            return "airbend_x"
        if t.startswith("Lands exiled this way cannot be played"):
            return "airland" if name in {"Aang, Airbending Master", "Airbender Ascension",
                         "Aang, Swift Savior // Aang and La, Ocean's Fury",
                         "Whirlwind Technique", "Glider Staff", "Airbender's Reversal"} else "shared:airland"
    if name in {"Impede Momentum", "Stall for Time", "Involuntary Cooldown", "Frostfist Strider"}:
        if t.startswith(("If a permanent has more than one stun counter",
                         "If a tapped permanent with a stun counter",
                         'Abilities that trigger when a permanent "becomes untapped"',
                         "Stun counters exist independently")):
            return "stun"
        if t.startswith("Stun counters replace untapping"):
            return "untap_step"
        if t.startswith("If untapping a permanent is part of a cost"):
            return "untap_cost"
    if "already tapped" in t and (name in {
            "Dreamdew Entrancer", "Frostfist Strider", "Waylaying Pirates",
            "Lodestone Needle // Guidestone Compass", "Impede Momentum", "Tranquilize",
            "Freeze in Place", "Gilded Scuttler", "Grappling Kraken", "Galvanic Giant // Storm Reading",
            "Sharae of Numbing Depths", "Solitary Sanctuary", "Succumb to the Cold", "Twisted Riddlekeeper"}):
        return "already"
    if name == "Fear of Sleep Paralysis" and t.startswith("While you control Fear of Sleep Paralysis, if a permanent"):
        return "fear"
    if "other way of tapping" in t and "not an activated ability" in t:
        return "tap_trigger"
    if t.startswith("Untapping an attacking creature") and name in {
        "Act of Heroism", "Aim High", "Bazaar Krovod", "Blessed Alliance", "Companion of the Trials",
        "Copperhorn Scout", "Dauntless Aven", "Djeru's Resolve", "Militia Rallier",
        "Mobile Garrison", "Najeela, the Blade-Blossom", "Prepare // Fight", "Taranika, Akroan Veteran",
        "Tenth District Veteran", "Village Bell-Ringer"}:
        return "attacker"
    return None
