"""Permanent status, training, connive and backup rulings."""
import re


def select(row, card):
    t = row["comment"].replace("’", "'")
    oracle = (card.get("card_faces") or [card])[0].get("oracle_text", "")
    if "Monstrosity " in oracle:
        if t.startswith("Once a creature becomes monstrous,"):
            return "once"
        if t.startswith("Monstrous isn't an ability"):
            return "status"
        if t.startswith("An ability that triggers when a creature becomes monstrous won't trigger"):
            return "depart"
    if t.startswith("If a creature has multiple instances of renown,"):
        return "shared:double"
    if t.startswith(("Renown won't trigger when a creature", "If a creature with renown deals combat damage to its controller", "If a renown ability triggers, but the creature leaves")):
        n = re.search(r"^Renown (\d+)", oracle, re.M)
        rule = "exclude" if t.startswith("Renown") else "redirect" if "redirected" in t else "gone"
        return f"{rule}:{n[1]}" if n else f"shared:{rule}:1"
    if t.startswith(("A creature's training ability triggers only", "Once a creature's training ability has triggered,")):
        return "shared:training"
    if t.startswith("A creature “trains” when a +1/+1 counter"):
        return "train"
    for prefix, key in (
        ("Backup confers only abilities", "gained"),
        ("If a backup ability causes another creature to gain", "retain"),
        ("If a backup ability targets the creature with backup", "self"),
        ("The abilities that backup grants to the target", "loss"),
        ("If the same creature is the target of more than one of Conclave", "triple"),
    ):
        if t.startswith(prefix):
            n = re.search(r"^Backup (\d+)", oracle, re.M)
            return f"backup:{key}:{n[1]}" if n else f"shared:backup:{key}:1"
    if t.startswith("If no card is discarded, most likely because that player's hand is empty"):
        return "shared:empty"
    if t.startswith("Once an ability that causes a creature to connive begins to resolve"):
        return "shared:priority"
    if t.startswith("If a resolving spell or ability instructs a specific creature to connive"):
        return "shared:departed"
    if t.startswith("Connive X is a variant of connive."):
        return "shared:multiple"
