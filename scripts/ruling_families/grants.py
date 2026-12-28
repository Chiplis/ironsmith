"""Free spells and timing permissions, starting at the grant or cast instruction.

shared scenarios use a representative spell against the common casting path.
"""
import re

_X_SUBJECTS = {"Astelli Reclaimer", "Dyadrine, Synthesis Amalgam", "Rocco, Cabaretti Caterer"}
_PALADINS = {"Ardenvale Paladin", "Embereth Paladin", "Garenbrig Paladin",
             "Locthwain Paladin", "Vantress Paladin"}


def select(row, card):
    text = row["comment"].lower().translate(str.maketrans("’“”", "'\"\"")).strip()
    name = row["card"]
    oracle = card.get("oracle_text", "").lower()
    if "without paying" in text and "plotted" not in text and "flashback" not in text:
        if text.startswith("if an effect allows you to cast ") and name in _X_SUBJECTS and "x " in text:
            return "named-x"
        if re.fullmatch(r"if [^.,]{1,85} has \{x\} in its mana cost, (?:you|they) must choose 0 as the value of x when casting it without paying its mana cost\.", text):
            return "shared:x"
        if (text.startswith(("if you cast a spell ", "if you cast a card ", "when you cast a spell "))
                and "alternative cost" in text and "mandatory additional cost" in text
                and "without paying its mana cost" in text and "kicker cost" not in text.split("without paying")[0]):
            return "shared:prices"
        if text.startswith('if you are instructed to cast a spell with overload ') and name not in {
            "Counterflux", "Mizzix's Mastery", "Break the Ice", "Rise and Shine"}:
            return "overload"
        if text.startswith("if an effect allows you to") and "can't cast that spell for its cleave cost" in text:
            return "shared:cleave"
        if text.startswith("if you cast a spell with converge without spending any mana"):
            if "target" not in oracle and "additional cost" not in oracle and not card.get("card_faces"):
                return "converge"
            return "shared:converge"
        if text.startswith("a card with no mana cost can't be cast normally"):
            if not card.get("mana_cost") and not card.get("card_faces") and not re.search(r"target|additional cost", oracle):
                return "costless"
        if text.startswith("if an effect allows you to cast a spell without paying its mana cost, you can't choose to cast it and pay"):
            return "shared:no-payment"
    if text.startswith("adamant effects check what mana was actually spent"):
        return "adamant" if name in _PALADINS else "shared:adamant"
    if text.startswith("if an effect allows a player to cast a spell spending mana") and "doesn't become generic" in text:
        return "shared:color"
    if text.startswith("casting a foretold card from exile follows the timing rules"):
        return "shared:foretell"
    if ("timing" in text and ("ignored" in text or "ignore timing" in text)
            and ("can't wait" in text or "cannot wait" in text)
            and ("resolution" in text or "resolv" in text)
            and "cast" in text and "other restrictions" not in text and "only during" not in text):
        return "shared:immediate"
    if ("normal timing" in text or "follow all timing" in text or "follow the normal timing" in text):
        if any(x in text for x in ("ignore", "flashback", "harmonize", "web-slinging", "foretell",
                                   "beam me up", "mayhem", "madness", "escape cost", "plot ")):
            return None
        if ("exil" in text or ("exile" in oracle and "graveyard" not in text and "library" not in text)) and ("cast" in text or "play" in text):
            return "shared:exile"
        if "from your graveyard" in text and "cast" in text and "cost" not in text:
            return "shared:graveyard"
        if "from your library" in text or "from the top of your library" in text:
            return "shared:library"
