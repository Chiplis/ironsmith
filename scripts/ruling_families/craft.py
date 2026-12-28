"""Craft, evidence, descend, forage, and inherent radiation triggers."""

import re


def select(row, card):
    text = row["comment"].lower().replace("’", "'").replace("“", '"').replace("”", '"')
    front = (card.get("card_faces") or [card])[0]
    name = front["name"]
    oracle = front.get("oracle_text", "").lower()
    for prefix, key in (
        ("in a game using the shared team turns option", "team"),
        ("rad counters are a kind of counter", "player"),
        ("rad counters don't go away as steps", "persist"),
    ):
        if text.startswith(prefix) and "rad counters" in text:
            return "shared:rad-" + key
    if text.startswith(("the back faces of some cards with craft refer", "you may exile tokens you control as part of the materials")):
        # Ore-Rich Stalactite requires instant or sorcery cards, never tokens.
        if name in ("Ore-Rich Stalactite", "Throne of the Grim Captain", "The Enigma Jewel", "Tetzin, Gnome Champion", "Eye of Ojer Taq"):
            return "shared:craft-" + ("tokens" if text.startswith("you") else "links")
        cost = re.search(r"craft with [^\n{]+((?:\{[0-9wubrg]+\})+)", oracle)
        if cost:
            return "craft-" + ("tokens" if text.startswith("you") else "links") + ":" + cost[1]
    if text.startswith("if you can't exile enough cards to meet or exceed the required mana value"):
        nums = re.findall(r"collect evidence (\d+)", oracle)
        if nums:
            return "shared:evidence:" + ",".join(nums)
    if text.startswith("some descend triggered abilities include intervening"):
        return "intervene" if name == "Coati Scavenger" else "shared:intervene"
    if text.startswith('cards with the ability word "descend n"'):
        if name == "Coati Scavenger":
            return "intervene"
        if name in ("Akawalli, the Seething Tower", "Basking Capybara", "Frilled Cave-Wurm", "Echo of Dusk", "Didact Echo"):
            return "boost"
        if name == "Join the Dead":
            return "shrink"
        return "shared:intervene"
    for prefix, key in (
        ("abilities that begin with", "once"),
        ("multiple cards have abilities that begin with", "late"),
        ("some cards refer to a player who has", "zones"),
        ("some cards refer to the number of times a player descended", "times"),
    ):
        if text.startswith(prefix) and "descended this turn" in text:
            if key == "times":
                return key if name == "The Mycotyrant" else "shared:times"
            return key if "at the beginning of your end step, if you descended" in oracle else "shared:" + key
    if name == "Bushy Bodyguard" and text.startswith("you decide whether to forage"):
        return "forage"
    if name == "Curious Forager" and text.startswith("you don't choose a target"):
        return "reflexive"
