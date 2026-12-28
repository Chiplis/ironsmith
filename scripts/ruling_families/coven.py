"""Intervening conditions, simultaneous entry, trigger order and Rooms."""


def select(row, card):
    t = row["comment"].lower().replace("’", "'").replace("“", '"').replace("”", '"')
    name = row["card"].split(" // ")[0]
    if t.startswith("many coven abilities, such as that of dawnhart wardens"):
        return "coven" if name in ("Candlegrove Witch", "Dawnhart Wardens", "Stalwart Pathlighter", "Ritual Guardian", "Contortionist Troupe") else "shared:coven"
    if name == "Redemption Choir" and t.startswith("you must control three or more creatures with different powers"):
        return "choir"
    if t.startswith("if a creature with a rally ability enters"):
        return "allies"
    if t.startswith("when an ally enters the battlefield under your control, each rally"):
        return "rally"
    if t.startswith("when an enchantment enters the battlefield under your control, each constellation"):
        return "constellation"
    if t.startswith("an aura spell that has an illegal target") and "constellation" in t:
        return "aura"
    if t.startswith("if a permanent with an eerie ability enters"):
        return "shared:eerie" if name == "Fear of Infinity" else "eerie"
    if t.startswith('an ability that triggers "whenever you fully unlock a room"'):
        return "fully"
    if t.startswith("some doors have abilities that trigger whenever you unlock"):
        if name in ("Cramped Vents", "Glassworks", "Mirror Room", "Roaring Furnace", "Surgical Suite", "Defiled Crypt"):
            return "door"
        return "shared:door"
    if t.startswith(("a card, spell, or permanent is an outlaw", "if an ability refers to an outlaw")):
        if name in ("At Knifepoint", "Hellspur Posse Boss", "Vihaan, Goldwaker", "Mine Raider", "Vial Smasher, Gleeful Grenadier", "Shoot the Sheriff", "Take the Fall", "Outlaws' Fury", "Rakish Crew", "Dead Before Sunrise", "Hellspur Brute", "Charred Graverobber"):
            return "outlaw"
        return "shared:outlaw"
    return {
        9347: "calix", 17930: "thrull", 17933: "artifact_land",
        17969: "no_cast", 47434: "fury", 51732: "crew", 58699: "outlaw",
    }.get(row["id"]) if name in ("Calix, Guided by Fate", "Doorkeeper Thrull", "Double Down", "Outlaws' Fury", "Rakish Crew", "Shoot the Sheriff") else None
