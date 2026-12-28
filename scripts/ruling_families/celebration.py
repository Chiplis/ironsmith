"""Entry replacements, celebration, and simultaneous ETB events."""
import re


_ENTRIES = {
    "all": [978, 35909, 55556], "others": [21420, 28771, 51894, 60970, 61001],
    "suppress": [31892, 31904, 68872, 69220], "leyline": [38591],
    "ranks": [35385], "warlord": [36293], "renata": [53080], "legion": [11942],
    "surfer": [62297], "squad": [20712],
}
_DIRECT = {i: rule for rule, ids in _ENTRIES.items() for i in ids}


def select(row, card):
    if row["id"] in _DIRECT:
        return _DIRECT[row["id"]]
    t = row["comment"].lower().replace("’", "'")
    oracle = card.get("oracle_text", "").lower()
    if "celebration" in t and "two or more nonland permanents entered" in oracle:
        if t.startswith("celebration abilities only care"):
            return "party:limit"
        if t.startswith("each celebration ability has"):
            return "party:effect"
        if t.startswith("the permanents that entered"):
            return "party:gone"
        if t.startswith("some celebration abilities trigger") and "celebration — at" in oracle:
            return "party:step"
    if "tribute" in t and (m := re.search(r"\btribute (\d+)", oracle)):
        for prefix, key in [
            ("the triggered ability will resolve even", "gone"),
            ("the choice of whether to pay tribute", "choice"),
            ("players can't respond to the tribute", "before"),
            ("if the opponent pays tribute", "paid"),
            ("for effects that check which player", "placer"),
            ("if the triggered ability has a target", "target"),
        ]:
            if t.startswith(prefix):
                if key == "target" and "target" not in oracle:
                    return
                return f"tribute:{m[1]}:{key}"
    if "ravenous" in oracle:
        if t.startswith("a creature with ravenous gets its counters"):
            return "ravenous:entry"
        if t.startswith("if a permanent spell with ravenous is copied"):
            return "ravenous:copy"
        if t.startswith("the triggered ability that checks to see if x is 5"):
            return "ravenous:x"
    if "devour" in t and (m := re.search(r"\bdevour (\d+)", oracle)):
        if t.startswith(("you may choose not to sacrifice any", "if you cast this as a spell, you choose how many")):
            return f"devour:{m[1]}:spell"
        if t.startswith(("if multiple creatures with devour", "you may sacrifice only creatures that are already")):
            return f"devour:{m[1]}:batch"
    if t.startswith(("the tokens all enter the battlefield at the same time",
                     "the token creatures all enter the battlefield at the same time",
                     "the tokens created by a single instance of myriad all enter")):
        if row["card"] == "Blade of Selves":
            return "blade"
        if re.search(r"(?:^|\n|, )myriad\b", oracle):
            return "myriad"
    if t.startswith("many creatures with offspring abilities") and row["card"] in {
        "Finch Formation", "Intrepid Rabbit", "Bushy Bodyguard", "Splash Lasher",
        "Thornplate Intimidator", "Thundertrap Trainer", "Agate Instigator",
        "Iridescent Vinelasher", "Manifold Mouse", "Darkstar Augur", "Starscape Cleric",
        "Steampath Charger", "Steelburr Champion", "Coruscation Mage",
    }:
        return "offspring"
