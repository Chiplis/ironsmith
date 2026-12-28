"""Use Oracle costs independently of the compiled payment programs."""
import re


def select(row, card):
    text = row["comment"].replace("’", "'")
    oracle = card.get("oracle_text", "")
    if text.startswith("If a card with no mana cost is given an alternative cost equal to its mana cost"):
        if any(t in card.get("type_line", "") for t in ("Instant", "Sorcery")):
            return "snapcaster"
    if row["card"] in ("Young Deathclaws", "Varolz, the Scar-Striped"):
        if row["id"] in (72244, 72245, 72247, 72248, 72249, 76513, 76515, 76516, 76517):
            return "grant:" + ("discount" if row["id"] == 72244 else "price")
        if row["id"] in (72246, 76514):
            return "grant:multiple"
    if row["id"] in (7813, 17705) or text.startswith((
        "Exiling the creature card with scavenge is part of the cost of activating",
        "Exiling the card with scavenge is part of the cost of activating",
    )):
        m = re.search(r"^Scavenge ((?:\{[0-9BCGURW]+\})+)", oracle, re.M)
        if m:
            return f"scavenge:{m[1]}:{card.get('power')}"
    m = re.search(r"^Emerge(?: from artifact)? \{(\d+)\}((?:\{[BCGURW]\})+)", oracle, re.M)
    if not m:
        return None
    for prefix, mode in (
        ("Colored mana components of emerge costs", "large"),
        ("You may sacrifice a creature with mana value greater", "large"),
        ("You may sacrifice an artifact with mana value greater", "large"),
        ("Emerge represents two static abilities", "normal"),
        ("Emerge from artifact is a variant", "normal"),
        ("The mana value of a creature spell with emerge", "normal"),
        ("If you cast a spell for another cost", "additional"),
        ("Once you begin to cast a spell with emerge", "normal"),
        ("You may sacrifice a creature with a mana value of 0", "zero"),
        ("You may sacrifice an artifact with a mana value of 0", "zero"),
        ("If you sacrifice a creature with {X} in its mana cost", "x"),
        ("A creature's mana value is determined solely by the mana symbols printed", "printed"),
        ("An artifact's mana value is determined solely by the mana symbols printed", "printed"),
        ("The creature chosen to be sacrificed is still on the battlefield", "source"),
        ("The artifact chosen to be sacrificed is still on the battlefield", "source"),
    ):
        if text.startswith(prefix):
            return f"{mode}:{m[1]}:{m[2]}:{int(card['cmc'])}"
