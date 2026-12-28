"""Actual expend thresholds, color receipts, adamant and ferocious."""
import re


def select(row, card):
    n = row["card"]
    r = row["comment"].lower().replace("’", "'").replace("“", '"').replace("”", '"')
    text = card.get("oracle_text", "")
    thresholds = re.findall(r"whenever you expend (\d+)", text, re.I)
    if thresholds:
        for phrase, key in (
            ('a permanent with an ability that triggers whenever you "expend n"', "late"),
            ('abilities that trigger whenever you "expend n"', "cross"),
            ("if the cost to cast a spell is increased, decreased, or changed because of additional or alternative costs, expend", "price"),
        ):
            if r.startswith(phrase):
                return key + ":" + ",".join(thresholds)
    copied = r.startswith("if this spell is copied, the copy will not have had")
    if n in {"Catharsis", "Wistfulness", "Deceit", "Emptiness", "Vibrance"} and (
        copied or "first and second abilities care about what mana" in r or
        "first and second abilities check to see if at least two mana" in r):
        colors = re.search(r"\{([WUBRG])/([WUBRG])\}", card["mana_cost"])
        return "elemental:" + "".join(colors.groups()) + (":copy" if copied else "")
    if n in {"Firespout", "River's Grasp", "Torrent of Souls", "Repel Intruders", "Dawnglow Infusion"} and (
        copied or r.startswith(("this spell cares about what mana", "this spell checks on resolution",
                                 "whether you choose to spend both", "if you spent both {g} and {w}"))):
        colors = re.search(r"\{([WUBRG])/([WUBRG])\}", card["mana_cost"])
        return "hybrid:" + "".join(colors.groups()) + (":copy" if copied else "")
    if n == "Cauldron's Gift" and r.startswith("the creature card you return with"):
        return "adamant:B"
    if n == "Outmuscle" and r.startswith("because state-based actions don't destroy"):
        return "adamant:G"
    if n == "Searing Barrage" and r.startswith("searing barrage's adamant ability"):
        return "adamant:R"
    if "Adamant" in text and r.startswith(("if an instant or sorcery spell has an adamant", "if at least three black mana was spent to cast foreboding fruit")):
        return "adamant:" + card["mana_cost"][-2]
    if "Ferocious" in text and r.startswith(("ferocious abilities of instants", "some ferocious abilities that appear on instants", "barrage of boulders deals damage only", "frontier mastodon's ferocious", "if you control a creature with power 4 or greater as wild slash resolves", "wild slash's ferocious ability")):
        # Some cards received both reminder rulings but only implement one.
        if r.startswith("some ferocious abilities") and "instead" not in text:
            return "shared:instead"
        if r.startswith("ferocious abilities of instants") and "instead" in text:
            return "shared:additional"
        return "ferocious"
    if n in {"Gyrus, Waker of Corpses", "Marath, Will of the Wild", "Verazol, the Split Current", "Kurbis, Harvest Celebrant", "Jeleva, Nephalia's Scourge"}:
        if "without being cast, then no mana was spent" in r:
            return "uncast"
        if r.startswith(("the amount of mana you spent to cast", "kurbis enters with a number of")):
            return "total"
        if r.startswith("if you copy kurbis while it is on the stack"):
            return "zero-copy"
    if n.startswith("Mythos of ") and r.startswith("if an effect copies the mythos spell"):
        return "mythos"
    if n == "Mythos of Nethroi" and r.startswith(("the abilities of the mythos", "the ability checks what mana", "mythos of nethroi can target")):
        return "nethroi"
    if n == "Graven Lore" and r.startswith(("if graven lore is copied", "if you cast graven lore without spending snow mana")):
        return "lore"
    return None
