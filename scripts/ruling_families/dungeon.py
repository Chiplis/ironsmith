"""Venture, dungeon completion and initiative scenarios."""


def select(row, card):
    t = row["comment"].lower().replace("’", "'")
    if not any(k in t for k in ("dungeon", "initiative", "undercity", "acererak")):
        return None
    for prefix, scenario in (
        ("acererak the archlich has an intervening if clause", "acererak"),
        ("if acererak is no longer on the battlefield as its first ability resolves", "acererak_removed"),
        ("gloom stalker will have double strike", "stalker"),
        ("cloister gargoyle's last ability works even if", "gargoyle"),
        ("nadaar doesn't need to have been on the battlefield", "nadaar"),
    ):
        if t.startswith(prefix):
            return scenario
    oracle = card.get("oracle_text", "").lower()
    if t.startswith("moving into a dungeon room will cause") and (
        "when this creature enters, venture into the dungeon." in oracle
    ):
        return "venture_etb"
    if t.startswith("there is no initiative in a game") and (
        "when this creature enters, you take the initiative." in oracle
    ):
        return "initiative_etb"
    for prefix, scenario in (
        ("a player may only have one dungeon in the command zone", "single"),
        ("choosing the dungeon or room to venture into is part of resolving", "choice"),
        ("dungeon cards are not part of a player's deck or sideboard", "outside"),
        ("dungeons are removed from the game as a state-based action", "completion"),
        ("if you somehow venture into the dungeon while a room's ability", "pending"),
        ("moving into a dungeon room will cause its room ability to trigger", "room"),
        ("once you resolve the last room ability of a dungeon", "completion"),
        ("the player venturing into the dungeon chooses which dungeon", "repeat"),
        ("to venture into the dungeon, a player moves their venture marker", "advance"),
        ("you can only move forward (well, downward) in a dungeon", "forward"),
        ("a player who currently has the initiative may take the initiative again", "retake"),
        ("if the player with the initiative leaves the game", "departure"),
        ("if you aren't in a dungeon when instructed to venture into undercity", "undercity"),
        ("if you're already in a dungeon when instructed to venture into undercity", "continue"),
        ("only one player can have the initiative at a time", "transfer"),
        ("similarly, when instructed to venture into undercity", "undercity"),
        ("there is no initiative in a game until an effect instructs", "transfer"),
        ("you cannot venture into undercity unless instructed", "restricted"),
        ("the initiative is a designation a player can have", "inherent"),
    ):
        if t.startswith(prefix):
            return "shared:" + scenario
    return None
