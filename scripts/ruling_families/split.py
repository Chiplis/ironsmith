"""Single-card behavior and spell faces for split cards, including Rooms."""

import re


def select(row, card):
    if card["layout"] != "split" or len(card.get("card_faces", ())) != 2:
        return None
    text = row["comment"].translate(str.maketrans("’“”", "'\"\"")).strip()
    if "mana value" in text or "copy" in text:
        return None
    left, right = card["card_faces"]
    if text.startswith(("Each split card has two names.", "Each Room card has two names.",
                        "If a player names a card, the player may name either half of a split card")):
        return "names"
    if text.startswith(("Each split card is a single card.", "Each Room card is a single card.")):
        return "discard"
    if text.startswith(("Split cards have two card faces on a single card.",
                        "Room cards have two card faces with a shared type line")):
        return "stack"
    if "Room" in left["type_line"]:
        if text.startswith("If a Room enters from any zone other than the stack"):
            return "locked-entry"
        if text.startswith("If neither door of a Room is unlocked"):
            return "no-name"
        if text.startswith("To cast a Room spell, choose a half"):
            return "cast-room"
        if text.startswith("Any time you have priority during a main phase of your turn"):
            return "timing"
        if text.startswith("Some abilities allow you to unlock a door"):
            return "unlock-domain"
        if text.startswith("Some abilities allow you to lock a door"):
            return "lock-domain"
        if text.startswith('An ability that triggers "whenever you fully unlock a Room"'):
            return "full-trigger"
        if text.startswith('An ability that triggers "when you unlock this door"'):
            return "door-trigger"
        return None
    if text.startswith("To cast a split card, choose one of its halves to cast"):
        # The exercise supplies permanents and graveyard cards but no combat,
        # attacking creatures, target spells or activated abilities.
        if card["name"] not in {"Odds // Ends", "Order // Chaos", "Warrant // Warden"}:
            return "no-fuse"
    if "Aftermath" in right["oracle_text"] and left["name"] != "Farm":
        if text.startswith("If another effect allows you to cast a split card with aftermath from any zone"):
            return "aftermath-exile"
    if "Fuse" in left["oracle_text"]:
        if text.startswith("If you're casting a split card with fuse from any zone other than your hand"):
            return "fuse-origin"
        if text.startswith("Some split cards with fuse have two halves that are both multicolored") and all(
            len(set(re.findall("[WUBRG]", f["mana_cost"]))) > 1 for f in (left, right)
        ):
            return "fuse-multicolor"
        if text.startswith("Some split cards with fuse have two monocolor halves") and all(
            len(set(re.findall("[WUBRG]", f["mana_cost"]))) == 1 for f in (left, right)
        ):
            return "fuse-single"
    return None
