"""Fixed-price spells whose rulings describe CR 601.2f cost ordering."""

import re


# Keep the independently printed mana strings for comparison with runtime quotes.
# Ignore costs with X, choices of mana, or a rate determined during resolution.
_PRICE = r"(?:\{(?:[0-9]+|[WUBRGC])\})+"
_KEYWORD = re.compile(
    r"^(Kicker|Multikicker|Flashback|Madness|Escape|Overload|Evoke|Spectacle|Miracle|"
    r"Beam me up|Harmonize|Bestow|Mutate|Blitz|Dash|Cleave|Warp|Buyback)"
    rf"(?: |—\s*)({_PRICE})(?=[ .,:—]|$)",
    re.MULTILINE,
)


def select(row, card):
    text = row["comment"].replace("’", "'").strip().lower()
    if "total cost" not in text or card.get("card_faces"):
        return None
    printed = card.get("mana_cost", "")
    oracle = card.get("oracle_text", "")
    if not re.fullmatch(_PRICE, printed) or "this spell costs" in oracle.lower():
        return None
    if not (
        text.startswith(("to determine a spell's total cost,", "to determine the total cost of a spell,"))
        and "add any cost increases" in text
        and "then apply any cost reductions" in text
        and "mana value" in text
    ):
        return None
    for match in _KEYWORD.finditer(oracle):
        keyword, price = match.groups()
        if keyword.lower().removeprefix("multi") in text:
            return f"{keyword}:{printed}:{price}"
    return None
