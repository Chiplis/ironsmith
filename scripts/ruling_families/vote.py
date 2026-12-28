"""Ballot visibility, player departures, spectacle and multiplayer drains."""
import re


def select(row, card):
    text = row["comment"].lower().replace("’", "'")
    name = row["card"]
    if "spectacle" in text and (m := re.search(r"Spectacle ((?:\{[BR0-9]+\})+)", card.get("oracle_text", ""))):
        for prefix, key in [
            ("in a multiplayer game, if an opponent loses life", "left"),
            ("a card's spectacle cost is the same", "amount"),
            ("spectacle cares only that an opponent lost life", "regain"),
            ("spectacle doesn't change when you can cast", "timing"),
        ]:
            if text.startswith(prefix):
                return f"spectacle:{key}:{m[1]}"
    if text.startswith(("the amount of life you gain from extort", "the extort ability doesn't target", "you may pay {w/b} a maximum of one time for each extort", "you may pay {w}{b} a maximum of one time for each extort")):
        return "extort"
    if text.startswith("count the number of opponents you currently have,") and "land enters" in text:
        return "dual"
    if text.startswith("if a card is brought into the game from outside the game, it will stay"):
        return "shared:outside"
    if text.startswith("in a multiplayer game, if ") and "owner leaves the game, the exiled card" in text and "one-shot effect" in text:
        if "return to the battlefield" in text:
            return "shared:many" if "the exiled cards" in text else "shared:one"
        if "return to its owner's hand" in text:
            return "shared:hand"
    if text.startswith("in a multiplayer game, if a player leaves the game, all cards that player owns leave as well"):
        if text.endswith("any effects that give the player control of permanents immediately end."):
            return "shared:revert"
        if "if you leave the game," in text and text.endswith((" are exiled.", " is exiled.")):
            return "shared:exile"
    if text.startswith(('the phrase "the vote is tied"', 'the phrase “the vote is tied”')):
        return "shared:tie"
    if name in ("Círdan the Shipwright", "Mob Verdict", "Vault 11: Voter's Dilemma", "Split Decision"):
        return None
    if text.startswith(("no player votes until", "you must vote for one of the available options",
                        "each player must vote for one of the available options",
                        "because the votes are cast in turn order", "because the votes are made in turn order",
                        "votes are cast in turn order", "players can't do anything after they finish voting",
                        "players can't do anything between voting and finishing the resolution",
                        "to secretly vote, each player writes down", "before secret votes are revealed,")):
        return "secret" if "secretly votes" in card.get("oracle_text", "").lower() else "vote"
    if text.startswith("if a creature with an enters-the-battlefield council's dilemma ability leaves"):
        if name in {"Orchard Elemental", "Lieutenants of the Guard", "Messenger Jays"}:
            return "absent"
        return "shared:absent"
    if text.startswith(("you make all your votes at the same time", "you must make your initial vote")):
        return "additional"
    return None
