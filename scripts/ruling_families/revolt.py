"""Leaving the battlefield, exploit timing, and simultaneous deaths."""
# Expected source triggers in a wipe with two allies (one token) and one
# enemy. The second number is the expectation if the source dies alone.
_WIPES = {
    "3:1": [1471, 14177, 47043, 64461, 70947, 72549, 76995, 34847],
    "4:1": [7034, 22570, 72473],
    "2:0": [5484, 16975, 28385, 38999, 41749, 43225, 51732,
            59815, 60083, 65698, 73085, 47544, 35128],
    "1:0": [26023],
    "2:1": [69251],  # Totentanz also triggers on its own death.
    "3:0": [64939, 49501, 57594],
}
_CASES = {i: "wipe:" + key for key, ids in _WIPES.items() for i in ids}
_CASES.update({
    16045: "own-artifact", 31331: "self", 35543: "self", 42080: "self",
    2099: "opponent", 38600: "opponent", 44698: "all", 23451: "all", 25600: "will",
    32145: "artifact", 2127: "anax", 39930: "moth", 21968: "wizard",
    31561: "counters", 52312: "counters", 53039: "counters", 59817: "negative",
    19883: "elenda", 18612: "drizzt", 74729: "seven",
})


def select(row, card):
    if row["id"] in _CASES:
        return _CASES[row["id"]]
    t = row["comment"].lower().replace("’", "'")
    text = card.get("oracle_text", "").lower()
    if "exploit" in t and "exploit" in text:
        if t.startswith("you choose whether to sacrifice a creature and which"):
            return "exploit:timing"
        if t.startswith("you can't sacrifice more than one creature to any one exploit"):
            return "exploit:one"
        if t.startswith("you can sacrifice the creature with exploit"):
            return "exploit:self"
        if t.startswith("if the creature with exploit isn't on the battlefield"):
            return "exploit:gone"
        if t.startswith("a creature with exploit "):
            return "exploit:other"
        if t.startswith("use the toughness of the exploited creature"):
            return "exploit:profane"
    if "left the battlefield under your control this turn" not in text:
        return
    for start, key in [
        ("tokens that leave the battlefield will satisfy a revolt", "token"),
        ("energy counters aren't permanents.", "energy"),
        ("revolt abilities check only", "multiple"),
        ("revolt abilities don't care why", "cause"),
        ("all cards in the aether revolt set with triggered revolt", "early"),
        ("some disappear abilities,", "early"),
    ]:
        if t.startswith(start):
            if "at the beginning of your end step" in text:
                mode = "end"
            elif "enters with" in text:
                mode = "two" if "enters with two" in text else "one"
            elif row["card"] in ("Decommission", "Fatal Push"):
                mode = "spell"
            else:
                mode = "enters"
            return f"left:{key}:{mode}"
