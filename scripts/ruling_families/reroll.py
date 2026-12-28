"""Exercise digital roll instructions, coin events and hideaway permutations."""


def select(row, card):
    text = row["comment"].replace("’", "'").replace("“", '"').replace("”", '"')
    name = row["card"]
    if text.startswith(("Any player who has controlled a permanent with a hideaway ability",
                        "Hideaway now causes you to put the rest",
                        "Previously, permanents with hideaway entered",
                        '"Hideaway N" means "When this permanent enters')):
        if name in {"Mosswort Bridge", "Howltooth Hollow", "Shelldock Isle", "Spinerock Knoll",
                    "Watcher for Tomorrow", "Windbrisk Heights"}:
            return "hide4t"
        if name in {"Fight Rigging", "Cemetery Tampering", "Collector's Cage", "Rabble Rousing",
                    "Widespread Thieving", "Wiretapping"}:
            return "hide5"
        if name == "Smuggler's Buggy":
            return "hide4"
        if name == "Evercoat Ursine":
            return "hide3"
    if text.startswith("Dice used must have equally likely outcomes"):
        sides = {"Arcane Endeavor": 8, "Bag of Tricks": 8, "Bucknard's Everfull Purse": 4,
                 "Ebony Fly": 6, "Grave Endeavor": 10, "Maddening Hex": 6,
                 "Netherese Puzzle-Ward": 4, "Reckless Endeavor": 12, "Sword of Hours": 12,
                 "Underdark Rift": 10, "Valiant Endeavor": 6, "Wild Endeavor": 4,
                 "Clay Golem": 8, "Neverwinter Hydra": 6}
        prefix = "shared:" if name in {"Clay Golem", "Neverwinter Hydra", "Chaos Dragon"} else ""
        return prefix + "fair" + str(sides.get(name, 20))
    if text.startswith(("If a die is rerolled, the original roll", "Results can be numbers not ordinarily possible")):
        prefix = "shared:" if name in {"Vedalken Squirrel-Whacker", "Pick-a-Beeble", "Centaur of Attention",
                                       "Captain Rex Nebula", "Slight Malfunction"} else ""
        return prefix + ("reroll" if text.startswith("If") else "extreme")
    if text.startswith("The die roll caused by the activated ability has no inherent effect"):
        return "plain"
    scenarios = {
        "Aleatory": ("timing", "You pick the target"),
        "Orcish Captain": ("timing", "You choose the target"),
        "Fiery Gambit": ("timing", "You must choose a target creature"),
        "Mana Clash": ("faces", "This card's coin flip"),
        "Goblin Assassin": ("faces", "This coin flip"),
        "Odds // Ends": ("faces", "The Odds coin flip"),
        "Ral Zarek": ("faces", "The five coins"),
        "Setzer, Wandering Gambler": ("called", "Some effects that instruct"),
        "Krark's Thumb": ("thumb", "If an effect tells you to flip more"),
        "Goblin Kaboomist": ("mine", "You flip the coin after"),
    }
    if name in scenarios and text.startswith(scenarios[name][1]):
        return scenarios[name][0]
    return None
