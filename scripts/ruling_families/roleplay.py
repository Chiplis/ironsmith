"""Printed role templates, token identity and simultaneous entry."""

import re


def select(row, card):
    r = row["comment"].strip().lower().replace("’", "'")
    n = row["card"]
    text = "\n".join(
        f.get("oracle_text", "") for f in card.get("card_faces") or [card]
    ).lower()
    if r.startswith(
        "cards in the wilds of eldraine main set create six different role tokens"
    ):
        if n == "Gylwain, Casting Director":
            return "role:monster,royal,sorcerer"
        m = re.search(
            r"(young hero|royal|monster|wicked|sorcerer|cursed|virtuous) role token",
            text,
        )
        if m:
            return "role:" + m[1]
    if r.startswith("enchantment tokens (such as roles)") and "enchantment" in text:
        return "depart"
    if (
        r.startswith("unless a token is a copy of another permanent")
        and n != "Evil Twin"
    ):
        return "names"
    if (
        "somehow enters" in r
        and "at the same time as another" in r
        and "copy of that" in r
    ):
        if n in {
            "Protean Raider",
            "Sakashima's Protege",
            "Metamorphic Alteration",
            "Callidus Assassin",
            "Malleable Impostor",
        }:
            return None
        if n in {"Copy Land", "Vesuva"}:
            return "clone:land"
        if n in {"Copy Enchantment", "Estrid's Invocation", "Mirrormade"}:
            return "clone:enchantment"
        return "clone:creature"
    if r.startswith(("if the copied token is copying", "if the copied token has {x}")):
        return "nested"
    if n in {"Moonlit Meditation", "Esix, Fractal Bloom"}:
        if r.startswith("if you create one or more tokens"):
            return "first"
        if r.startswith("if you choose not to apply the replacement effect"):
            return "declined"
        if "can apply to any token" in r:
            return "noncreature"
    if n == "Stridehangar Automaton" and r.startswith(
        "if another effect modifies which or how many tokens"
    ):
        return "order"
    if n == "Crafty Cutpurse":
        if "retroactively change the control" in r:
            return "earlier"
        if "if an opponent controls anointed procession" in r:
            return "take"
        if r.startswith("the above procedure means"):
            return "two"
    if n == "Hallowed Moonlight" and r.startswith(
        "after hallowed moonlight resolves, if a creature token"
    ):
        return "moonlight"
