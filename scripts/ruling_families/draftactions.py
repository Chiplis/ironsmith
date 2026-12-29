"""Reach the relevant draft pick. Report absent decisions separately."""
_ACTIONS = {
    "Animus of Predation": ([2488, 2489, 2491], "remove a drafted card face up"),
    "Canal Dredger": ([9562, 9564], "choose a recipient for a last pick"),
    "Cogwork Grinder": ([12190, 12193, 12194, 12195], "remove a drafted card face down"),
    "Deal Broker": (range(15833, 15841), "offer or accept a post-draft trade"),
    "Illusionary Informant": ([32376], "turn the Informant down and select a player"),
    "Whispergear Sneak": ([74985, 74986, 74987], "inspect another booster"),
}


def select(row, card):
    if row["card"] == "Cogwork Spy" and row["id"] in (12199, 12200):
        return "spy"
    if row["card"] == "Lore Seeker" and row["id"] in range(39598, 39602):
        return "booster"
    if row["card"] == "Spire Phantasm" and row["id"] == 61717:
        return "guess"
    if row["card"] == "Cogwork Tracker" and row["id"] == 12204:
        return "absent"
    if row["card"] == "Spire Phantasm" and row["id"] == 61716:
        return "last"
    ids, action = _ACTIONS.get(row["card"], ((), None))
    if row["id"] in ids:
        return "unsupported:" + action
