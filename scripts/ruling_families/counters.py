"""Counter placement, proliferate, state-based actions and damage counters."""
import re


def select(row, card):
    text = row["comment"].translate(str.maketrans("’“”", "'\"\""))
    front = (card.get("card_faces") or [card])[0]
    oracle = front.get("oracle_text", "")
    if text.startswith(("To proliferate, you can choose any permanent that has a counter",
                        "When you proliferate, you can choose any permanent that has a counter")):
        kind = "eligible"
    elif text.startswith(("If a player or permanent has more than one kind of counter on it, and you choose",
                          "If a permanent or player has more than one kind of counter on them, and you choose",
                          "While proliferating, if you choose a permanent or player with multiple kinds")):
        kind = "all_kinds"
    elif text.startswith('An ability that triggers "Whenever you proliferate" triggers even if'):
        kind = "empty"
    elif text.startswith("Players can respond to a spell or ability whose effect includes proliferating."):
        kind = "priority"
    elif text.startswith("Any effects (such as proliferate) that interact with counters a player gets"):
        kind = "rad"
    elif text.startswith(("While proliferating twice, players can't respond", "While proliferating multiple times, players can't respond",
                          "If you proliferate twice, you don't have to choose the same set",
                          "If you proliferate multiple times, you don't have to choose the same set",
                          "You proliferate twice all while Roalesk's last ability is resolving.")):
        return "twice:shared"
    else:
        kind = None
    if kind:
        direct = card["name"] in ("Contentious Plan", "Steady Progress")
        return f"{kind}:spell" if direct else f"{kind}:shared"

    if text.startswith(("If a permanent ever has both +1/+1 counters and -1/-1 counters on it at the same time, they're removed in pairs",
                        "If a creature has +1/+1 counters and -1/-1 counters on it, state-based actions remove the same number of each so that it has only one kind of those counters on it. For example,")):
        return "cancel"
    if text.startswith(("Finality counters work on any permanent", "If a permanent with a finality counter on it would be put into a graveyard")):
        return "finality_any"
    if text.startswith("Finality counters don't stop permanents from going to zones other than"):
        return "finality_move"
    if text.startswith("Finality counters aren't keyword counters"):
        return "finality_strip"
    if text == "Multiple finality counters on a single permanent are redundant.":
        return "finality_multiple"
    if text.startswith(("If a creature somehow loses all of its +1/+1 counters, it can adapt again",
                        "You can always activate an ability that will cause a creature to adapt.")):
        for line in oracle.splitlines():
            m = re.search(r": Adapt (\d+)\b", line)
            if m:
                return f"adapt:{m[1]}"
    if text.startswith(("A player with ten or more poison counters loses the game. This is a state-based action",
                        "A player who has ten or more poison counters loses the game. This is a state-based action")):
        return "poison"
    if text.startswith("Damage dealt by a creature with toxic grants the same number of counters"):
        mode = "multiply"
    elif text.startswith("Toxic doesn't change the amount of combat damage"):
        mode = "damage"
    elif text.startswith("If a creature with toxic deals combat damage to a creature or planeswalker"):
        mode = "recipient"
    elif text.startswith("Multiple instances of toxic are cumulative."):
        mode = "stack"
    elif text.startswith("Conversely, replacement effects that apply to the number of counters put on a player can modify"):
        mode = "vorinclex"
    else:
        mode = None
    if mode:
        toxic = re.search(r"(?:^|, )toxic (\d+)", oracle.lower(), re.M)
        if toxic and "Creature" in front["type_line"] and front.get("power", "").isdigit():
            return f"{mode}:{toxic[1]}"
        return f"{mode}:shared"
    if text.startswith("To double the number of +1/+1 counters on a "):
        return "double_plus"
    if text.startswith("To double the number of each kind of counter on "):
        return "double_all"
    if text.startswith("If you control two Corpsejack Menaces, the number of +1/+1 counters"):
        return "corpsejack"
    return None
