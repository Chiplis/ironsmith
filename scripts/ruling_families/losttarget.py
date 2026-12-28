"""Single-target nonresolution. Exclude cards with ambiguous target-bearing instructions."""
import re


def select(row, card):
    text = row["comment"].lower().replace("’", "'")
    if "illegal target" not in text or "targets" in text:
        return None
    if not re.search(r"(won't|doesn't|does not|will not) resolve", text):
        return None
    oracle = card.get("oracle_text", "").lower()
    if len(re.findall(r"\btarget\b", oracle)) != 1 or "choose one —" in oracle:
        return None
    if any(x in text for x in ("some spells", "some abilities", "some effects", "another target", "aura spell", "mutating")):
        return None
    if "target player" in oracle or "target opponent" in oracle:
        return None
    # A target in reminder text, a nested trigger, an alternate cost,
    # a modal instruction or a required group needs a bespoke setup.
    if any(x in oracle for x in ("target cards", "• ", "with defender and", "awaken ", "become the target of", "when you do,", "when you do ", "they control", "defending player controls", "target creature that player controls")):
        return None
    if row["card"] in {"Glimmering Angel", "Insatiable Appetite", "Sword of Fire and Ice",
                       "Sword of Light and Shadow", "Vengeful Pharaoh", "Brave the Wilds"}:
        return None
    if row["card"] in {"Blue Sun's Twilight", "Stolen by the Fae", "Repeal",
                       "Release the Gremlins", "Blink of an Eye", "Into the Roil",
                       "Dismantling Blow", "Elvish Fury", "Requiting Hex",
                       "Searing Barrage", "Turn into a Pumpkin"}:
        return "paid"
    if row["card"] == "Necrotic Plague":
        return "plague"
    if "target creature spell" in oracle:
        return "counter_creature"
    if "target spell" in oracle or "target noncreature spell" in oracle:
        return "counter"
    if "{x}" in oracle or "{X}" in card.get("mana_cost", ""):
        return "x"
    return "lost"
