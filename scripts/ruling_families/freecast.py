"""Free-cast price, X and timing checks, restricted to known cast routes."""
import re

_X = "has {X} in its mana cost, you must choose 0 as the value of X when casting it without paying its mana cost."
_MV = "The mana value of a spell cast without paying its mana cost is determined by its mana cost, even though that cost wasn't paid."


def select(row, card):
    text = row["comment"].strip().translate(str.maketrans("’“”", "'\"\""))
    if "without paying" not in text or "flashback" in text.lower():
        return None
    rules = card.get("oracle_text", "")
    if re.search(r"^Plot (?:\{|—)", rules, re.M):
        if text.startswith("You can't cast a plotted card on the same turn") and "during your main phase while the stack is empty" in text:
            if not re.search(r"\btarget\b|additional cost", rules, re.I):
                return "plot_timing"
    # Explicit keywords only: spells that grant suspend or cascade to other
    # objects are different scenarios. The simple board supplies one creature.
    if re.search(r"^Suspend (?:\d+|X)", rules, re.M):
        if any(t in rules.lower() for t in ("target card", "target artifact", "target nonbasic", "target enchantment")):
            return None
        if text == _MV:
            return f"suspend_mv:{int(card['cmc'])}"
        route = "suspend"
    elif re.search(r"^Cascade\b", rules, re.M) and card["cmc"] > 1:
        route = "cascade"
    elif re.search(r"\bdiscover [1-9]", rules, re.I):
        route = "discover"
    else:
        return None
    if text in ("If the card " + _X, "If the discovered card " + _X):
        return route + "_x"
    if (text.startswith(('If you cast a card "without paying its mana cost', 'If you cast a spell "without paying its mana cost'))
            and "can't choose to cast it for any alternative costs" in text
            and "pay additional costs" in text and "mandatory additional costs" in text):
        return route + "_prices"
    return None
