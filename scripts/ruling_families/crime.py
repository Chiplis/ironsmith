"""Target announcements, crime history, multiple ward and sacrifice triggers."""


def select(row, card):
    r = row["comment"].lower().strip().replace("’", "'")
    f = (card.get("card_faces") or [card])[0]
    t = f.get("oracle_text", "").lower()
    name = row["card"]
    if "crime" in r:
        key = "" if "whenever you commit a crime" in t else "shared:"
        if r.startswith("a player commits a crime as they cast"):
            return key + "scope"
        if r.startswith("a player can commit only one crime"):
            return key + "one"
        if r.startswith("changing the target or targets") and "initial targets" in r:
            return key + "change"
        if r.startswith("the spell or ability that constituted a crime"):
            return key + "counter"
        if r.startswith(
            "for example, an ability that triggers when you cast a spell that targets an opponent"
        ):
            return key + "order"
        if "forsaken miner's last ability triggers only if" in r:
            return "grave"
    if r.startswith(
        "if a player casts a spell that targets multiple permanents their opponent controls with ward"
    ):
        if name == "Dancing Sword":
            return None
        if name in {"Plate Armor", "Winged Boots"}:
            return "gear"
        if name in {"Svyelun of Sea and Sky", "Dragon's Disciple"}:
            return "grant"
        if "ward" in t:
            return "ward"
    if "with ward" in r and "won't be countered" in r and "can't be countered" in t:
        return "uncounterable"
    if name == "Lithomantic Barrage" and "ward keyword ability" in r:
        return "uncounterable"
    if r.startswith("if a creature with ward is equipped with"):
        return "double"
    if name in {
        "Bronze Guardian",
        "Coppercoat Vanguard",
        "Gold-Forged Thopteryx",
        "Innkeeper's Talent",
        "Long River Lurker",
    } and r.startswith("once a ward ability"):
        return "lost"
    if name == "Iymrith, Desert Doom" and "untap it in response" in r:
        return "late"
    if (
        "becomes the target of a spell" in r
        and "sacrific" in r
        and "sacrifice" in t
        and name
        in {
            "Dream Strix",
            "Frost Walker",
            "Illusionary Servant",
            "Phantasmal Abomination",
            "Phantasmal Bear",
            "Phantasmal Dreadmaw",
            "Phantom Beast",
        }
    ):
        return "illusion"
    if r.startswith("prowess triggers only once for any spell") and "prowess" in t:
        return "multi"
    if "second spell" in r and name in {
        "Incursion Specialist",
        "Jori En, Ruin Diver",
        "Thunder Drake",
        "Pyromancer's Assault",
        "Ledger Shredder",
        "Lotho, Corrupt Shirriff",
        "Monk of the Open Hand",
        "Kraum, Ludevic's Opus",
    }:
        return "second"
    if (
        name == "Aetherflux Reservoir"
        and "number of spells you've cast is counted" in r
    ):
        return "reservoir"
    return None
