"""Direct Case lifecycle, ability gates, and previous-turn Werewolf checks."""

_SPECIAL = {
    9958: "damage",
    9959: "damage",
    9963: "combat",
    9967: "gone",
    9976: "empty",
    10016: "grave",
    9988: "equipment",
    9989: "vehicle",
    9993: "vehicle",
    9995: "sick",
    10063: "copy",
    10069: "copy",
    10068: "copy",
    9381: "moon",
    70898: "wolf",
    3450: "counter",
    3451: "counter",
    31679: "buff",
    31789: "buff",
    32442: "buff",
    32444: "buff",
    45289: "buff",
    31303: "pack",
    47697: "pup",
    55216: "burn",
}


def select(row, card):
    i = row["id"]
    if i in _SPECIAL:
        return _SPECIAL[i]
    r = row["comment"].lower().replace("’", "'").replace("“", '"').replace("”", '"')
    if r.startswith(
        (
            "to trigger the werewolf's back face",
            "the abilities that transform a werewolf back and forth",
        )
    ):
        return "wolf"
    if "Case" not in card.get("type_line", ""):
        return None
    if r.startswith(
        (
            "once a case becomes solved",
            "each case has two special keyword abilities",
            "cases don't lose their other abilities",
        )
    ):
        return "life"
    if i in (9956, 9957, 9999, 10000, 10008, 10009, 10043, 10044, 10052, 10053):
        return "life"
    text = card["oracle_text"].split("Solved — ")[-1]
    gate = (
        "activated"
        if ":" in text.split(" (")[0]
        else "trigger" if text.startswith(("At ", "When", "Whenever")) else "static"
    )
    for phrase, key in [
        ('the meaning of "solved" differs', "activated"),
        ('"solved — [triggered ability]', "trigger"),
        ('"solved — [static ability]', "static"),
    ]:
        if r.startswith(phrase):
            return key if gate == key else "shared:" + key
