"""Direct Aura scenarios and clearly marked shared attachment interactions."""

import re

_BESTOW = {
    "auras attached to a creature don't become tapped": "bestow_tap",
    "if a permanent with bestow enters the battlefield by": "bestow_entry",
    "on the stack, a spell with bestow is either": "bestow_stack",
    "a spell with bestow is either a creature spell": "bestow_stack",
    "unlike other aura spells, an aura spell with bestow": "bestow_illegal",
    "unlike other auras, an aura with bestow isn't": "bestow_detach",
}
_ARMOR = {
    "if a creature enchanted with an aura that has umbra armor has indestructible": "indestructible",
    "if a creature you control is enchanted with multiple auras that have umbra armor": "multiple",
    "umbra armor has no effect if the enchanted creature is put into a graveyard": "sacrifice",
    "umbra armor's effect is applied no matter why": "lethal",
    "umbra armor's effect is mandatory": "destroy",
    "umbra armor's effect is not regeneration": "combat",
}
_ROLES = {
    "a permanent can have multiple roles attached": "other",
    "hexproof and shroud won't prevent a role": "shroud",
    "if a permanent has more than one role attached": "newest",
    "in rare cases, a spell or ability might attempt to create a role token": "protected",
    "roles are colorless enchantment tokens": "types",
    "some spells and abilities that create role tokens require targets": "illegal",
}


def select(row, card):
    rule = row["comment"].strip().lower().replace("’", "'")
    oracle = card.get("oracle_text", "").lower()
    if "bestow" in oracle:
        for phrase, key in _BESTOW.items():
            if rule.startswith(phrase):
                return key
    if (
        "umbra armor" in oracle
        and "Aura" in card["type_line"]
        and "enchant creature" in oracle
    ):
        for phrase, key in _ARMOR.items():
            if rule.startswith(phrase):
                return "armor_" + key
    if (
        rule.startswith("an aura spell without bestow that has an illegal target")
        and "constellation" in oracle
    ):
        return "aura_illegal"
    if rule.startswith(
        "equipment attached to a creature doesn't become tapped when that creature becomes tapped"
    ):
        return "shared:tap"
    if rule.startswith(
        "a creature that is equipped is considered modified no matter who controls"
    ):
        return "shared:gear"
    if rule.startswith(
        (
            "an aura controlled by an opponent does not cause a creature you control to be modified",
            "an aura controlled by another player does not cause a creature you control to be modified",
        )
    ):
        return "shared:aura"
    if "role" in rule:
        text = oracle + " ".join(
            f.get("oracle_text", "").lower() for f in card.get("card_faces", [])
        )
        role = re.search(
            r"(cursed|monster|royal|sorcerer|wicked|young hero) role token", text
        )
        if role:
            for phrase, key in _ROLES.items():
                if rule.startswith(phrase):
                    return "shared:role:" + key + ":" + role.group(1)
