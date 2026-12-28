"""Additional resolution and trigger windows, including granted keywords."""
import re


def select(row, card):
    t = row["comment"].lower().replace("’", "'")
    name = row["card"]
    text = card.get("oracle_text", "")
    faces = card.get("card_faces", [])
    if len(faces) == 2 and "Omen" in faces[1].get("type_line", ""):
        if t.startswith("as a player casts an omen card"):
            return "choice"
        if t.startswith("if an omen spell has one or more targets"):
            return "fizzle" if "target" in faces[1]["oracle_text"] else "shared:fizzle"
    if t.startswith("to time travel, look at each permanent"):
        return "travel" if name == "All of History, All at Once" else "shared:travel"
    if t.startswith("time counters are usually found on cards with suspend"):
        return "lore" if name == "All of History, All at Once" else "shared:lore"

    for prefix, key in (
        ("each of apex devastator's four cascade abilities", "repeat:4"),
        ("no matter what spell you cast with the first cascade ability", "repeat:2"),
        ("you can't cast forceful denial targeting itself", "denial"),
        ("the delirium ability will check your graveyard at the moment you finish casting bloodbraid", "delirium"),
        ("aurora phoenix's last ability triggers only if", "phoenix"),
        ("you can cast daring discovery with no targets", "daring"),
        ("each time you cast arc blade", "blade"),
        ("in a commander game where this card is your commander, you cannot suspend", "command"),
    ):
        if t.startswith(prefix):
            return key
    if name == "Arc Blade" and t.startswith("if the chosen target is an illegal target"):
        return "blade-fizzle"
    if name == "Delay" and t.startswith("if the target spell is face down"):
        return "delay"
    if "cascade" in t and not (re.search(r"^Cascade\b", text, re.M) and card.get("cmc", 0) >= 3):
        for prefix, key in (
            ("cascade triggers when you cast", "order"),
            ("if a spell with cascade is countered", "counter"),
            ("when the cascade ability resolves, you must exile", "decline"),
            ("due to a 2021 rules change to cascade", "faces"),
            ("the mana value of a split card is determined by the combined", "split"),
            ("if a spell has multiple instances of cascade", "multi"),
        ):
            if t.startswith(prefix):
                if name == "Bloodbraid Marauder" and key in ("counter", "order", "decline"):
                    return "marauder:" + key
                return "shared:" + key + ":cascade"
    if "discover" in t and not re.search(r"\bdiscover [1-9]", text, re.I):
        for prefix, key in (
            ("when you discover, you must exile cards", "decline"),
            ("if you can't cast the discovered card", "impossible"),
            ("if you discover an adventurer card", "faces"),
            ("the mana value of a split card is determined by the combined", "split"),
        ):
            if t.startswith(prefix):
                return "shared:" + key + ":4"
    if "suspend" not in t:
        return None
    if name == "Curse of the Cabal":
        if t.startswith("if the first triggered ability of suspend"):
            return "curse"
        if t.startswith("suspend is a keyword that represents"):
            return "curse-cycle"
    if re.search(r"^Suspend (?:\d+|X)\b", text, re.M):
        return None
    for prefix, key in (
        ("if the first triggered ability of suspend", "stifle_tick"),
        ("when the last time counter is removed, the second triggered ability", "external"),
        ("if the second triggered ability is countered", "stifle_cast"),
        ("due to a recent rules change to suspend", "decline"),
        ("a creature cast using suspend will enter", "haste"),
        ("if an effect refers to a \"suspended card,", "status"),
        ("suspend is a keyword that represents three abilities", "lifecycle:4"),
        ("exiling a card with suspend isn't casting", "special"),
        ("cards exiled with suspend are exiled face up", "face_up"),
        ("you can exile a card in your hand using suspend", "timing"),
    ):
        if t.startswith(prefix):
            if name == "Epochrasite" and key in ("stifle_tick","external","stifle_cast","decline","haste","face_up"):
                return "epoch:" + key
            return "shared:suspend:" + key
