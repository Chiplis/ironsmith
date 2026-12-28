"""Control of players, forced plays, restart effects, and player lifetimes."""

_CONTROL = {
    "Cruel Entertainment",
    "Emrakul, the Promised End",
    "Mindslaver",
    "Secret of Bloodbending",
    "Sorin Markov",
    "The Dominion Bracelet",
    "Worst Fears",
}


def select(row, card):
    n, i = row["card"], row["id"]
    r = row["comment"].lower().replace("’", "'")
    if n == "Karn Liberated" and 36017 <= i <= 36029:
        return "restart"
    if n == "Word of Command" and i in {
        75912,
        75914,
        75916,
        75917,
        75919,
        75920,
        75921,
    }:
        return "force"
    if n not in _CONTROL:
        return
    if n == "Sorin Markov" and i in (60822, 60824):
        return "sorin"
    if "player-controlling effects" in r:
        return "overwrite"
    if "still the active player" in r:
        return "active"
    if "also continue" in r:
        return "own"
    if "all choices and decisions" in r:
        return "route"
    if "resources" in r:
        return "resources"
    if "illegal decisions" in r:
        return "legal"
    if "only control" in r and "permanents" in r:
        return "permanents"
    if "gain control of yourself" in r:
        return "self"
    if "concede" in r:
        return "concede"
    if i in (76015, 60826, 57275):
        return "skip"
    if i in (20608, 14183):
        return "depart"
    if i == 14181:
        return "both"
    if i == 14192:
        return "view"
