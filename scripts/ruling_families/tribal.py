"""Sliver grants, kindred card types, delirium, party, and creature choices."""
import re


def sliver(text, oracle):
    if text.startswith("Abilities that Slivers grant, as well as power/toughness boosts, are cumulative."):
        action = "stack"
    elif text.startswith(("If the creature type of a Sliver changes so it's no longer a Sliver,",
                          "If you change the creature type of a Sliver you control so it's no longer a Sliver,")):
        action = "lose"
    elif text.startswith("Slivers in this set affect only Sliver creatures you control."):
        action = "scope"
    elif "nonlethal damage dealt to" in text and "Sliver leaves the battlefield" in text:
        action = "damage"
    else:
        return None
    grant = re.match(r"(All Slivers|All Sliver creatures|Sliver creatures you control) (get|have) (.*)", oracle)
    if not grant:
        return None
    scope = "mine" if "you control" in grant[1] else "all"
    part = grant[3]
    buff = re.fullmatch(r"\+(\d)/\+(\d)\.", part)
    if buff:
        effect = f"{buff[1]}:{buff[2]}"
    elif action == "damage":
        return None
    elif part.startswith('"'):
        if part.startswith(('"When', '"At ')):
            effect = "trigger"
        elif ":" in part:
            effect = "activate"
        else:
            return None
        effect += ":" + str(oracle.count(' have "'))
    else:
        keyword = part.split(".")[0]
        if keyword not in {"flying", "first strike", "double strike", "haste", "trample",
                           "vigilance", "lifelink", "deathtouch", "indestructible",
                           "reach", "shadow", "shroud", "defender", "menace"}:
            return None
        effect = "keyword:" + keyword
    return f"sliver:{action}:{scope}:{effect}"


def select(row, card):
    text = row["comment"].replace("’", "'").replace("“", '"').replace("”", '"')
    line = card.get("type_line", "")
    if "Sliver" in line and "Sliver" in text:
        return sliver(text, card.get("oracle_text", ""))
    if line.startswith("Kindred "):
        if text.startswith("While it appears only on cards that already have other card types, kindred"):
            return "kindred:" + line.split()[1]
        if 'originally printed with the "tribal" card type.' in text and "kindred" in text:
            return "legacy:" + line.split()[1]
        if text.startswith("Each of these Equipment has two subtypes listed on its type line."):
            return "equipment"
    if text.startswith(("To determine \"the number of creatures in your party,\"",
                        "An ability referring to the number of creatures in your party gets a number",
                        "If a creature has more than one party creature type, and there are multiple ways")):
        return "party"
    if text.startswith(("The card types in Magic are artifact, battle, creature, enchantment, instant, kindred,",
                        "The card types in Magic include artifact, battle, creature, enchantment, instant, kindred,",
                        "Card types that can appear on cards in a graveyard are artifact, battle, creature, enchantment, instant, kindred,")):
        return "all-types"
    if text.startswith("The number of card types matters, not the number of cards."):
        return "delirium"
    if text.startswith("In some rare cases, you can have a token or a copy of a spell in your graveyard"):
        return "token"
    choice = re.match(r"(?:To choose a creature type, )?[Yy]ou must choose an existing creature type, such as (\w+) or (\w+)\.", text)
    if choice and "artifact" in text:
        return "choose:" + choice[1] + ":" + choice[2]
    return None
