"""Rules for dice and flips. Shared examples identify representative checks."""


def select(row, card):
    text = row["comment"].replace("’", "'").replace("“", '"').replace("”", '"')
    card_name = row["card"]
    if text.startswith("Some effects may modify the result of a die roll."):
        return "shared:modified"
    if text.startswith(("While playing Planechase, rolling the planar die will cause",
                        'If an ability triggers "whenever you roll a die," it will trigger whenever you roll any die')):
        return "shared:planar"
    if text.startswith("Some effects instruct you to roll again. This uses the same number and type"):
        return "shared:delina"
    if text.startswith("Dice are identified by the number of faces each one has."):
        return "shared:d20"
    if text.startswith("Each die is identified by the number of faces it has. A six-sided die"):
        return "shared:d6"
    if text.startswith("Something in the game must tell you to roll a die."):
        return "shared:coin-is-not-die"
    if text.startswith("Some abilities, like that of Pixie Guide and Barbarian Class, replace rolling"):
        return "shared:ignore"
    if text.startswith("Some Class cards have an effect that increases when more are under your control. For example, if you have multiple Barbarian Class"):
        return "classes" if card_name == "Barbarian Class" else "shared:classes"
    if text.startswith('An effect that says "choose a target, then roll a d20"'):
        return "target" if card_name == "Spiked Pit Trap" else "shared:target"
    if text.startswith(("The instruction to roll a die and the effect that occurs because of the result",
                        "An ability that tells you to roll a die will also specify what to do with the result")):
        return "table" if card_name == "Hoarding Ogre" else "shared:table"
    cases = {
        "Boompile": ("boompile", ("You flip a coin as Boompile",)),
        "Chance Encounter": ("chance", ("You can only win a coin flip",)),
        "Delina, Wild Mage": ("delina", ("Delina, Wild Mage has received an update to its Oracle text. Specifically, rolling again",)),
        "Edgar, King of Figaro": ("edgar", ("If an effect tells you to flip multiple coins at once", "Some effects that instruct a player to flip a coin care only")),
        "Goblin Bangchuckers": ("bangchuckers", ("If the permanent or player is an illegal target", "You choose the target when you activate")),
        "Karplusan Minotaur": ("minotaur", ("If a spell or ability uses a coin flip", "The Minotaur's last two abilities will trigger", "The coin flip rules have changed.")),
    }
    if card_name in cases:
        key, starts = cases[card_name]
        if text.startswith(starts):
            return key
    if card_name in ("Okaun, Eye of Chaos", "Zndrsplt, Eye of Wisdom") and text.startswith("If an effect has a player flip a coin"):
        return "winner"
    if card_name == "Netherese Puzzle-Ward":
        if text.startswith("Any die roll that is ignored"):
            return "ignore-highest"
        if text.startswith("If you're instructed to roll multiple dice"):
            return "highest"
    return None
