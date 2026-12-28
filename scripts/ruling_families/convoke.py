"""Tap-to-pay rules that exercise the subject's printed keyword or scoped cost."""

import re


def select(row, card):
    text = (card.get("card_faces") or [card])[0].get("oracle_text", "")
    rule = " ".join(row["comment"].replace("’", "'").lower().split())
    # These two effects ask for payment during resolution or grant a
    # separate spell a price. Exercise the common payment step only.
    shared = row["card"] in ("Waterbending Lesson", "Hama, the Bloodbender")
    prefix = "shared:" if shared else ""
    if shared or "Ward Waterbend" in text or re.search(
        r"(?im)^(?:exhaust — )?waterbend \{(?:\d+|X)\}|^as an additional cost to cast this spell, (?:you may )?waterbend \{",
        text,
    ):
        if rule.startswith('"waterbend [cost]" means "pay [cost].'):
            return prefix + "waterbend"
        if rule.startswith(
            (
                "even if the cost of the spell or ability that waterbend is part of",
                "if a waterbend cost is part of the total cost",
            )
        ):
            return prefix + "waterbend_limit"
        if (
            rule.startswith(
                "if an artifact or creature you control has a mana ability with {t}"
            )
            and "waterbend" in rule
        ):
            return prefix + "waterbend_mana"
        if rule.startswith(
            "you can tap any untapped creature or artifact you control to pay a waterbend cost"
        ):
            return prefix + "waterbend_fresh"
    text = card.get("oracle_text", "")
    if rule.startswith(
        "the cost to activate a creature's outlast ability includes"
    ) and re.search(r"^Outlast \{", text, re.M):
        return "outlast"
    match = re.search(r"(?im)^(?:flash; )?(convoke|improvise)\b", text)
    if not match or "can't spend mana to cast" in text:
        return None
    keyword = match.group(1).lower()
    if keyword not in rule:
        return None
    if rule.startswith(f"because {keyword} isn't an alternative cost"):
        return "alternative"
    if (
        rule.startswith(
            (
                "if a creature you control has a mana ability with {t}",
                "if an artifact you control has a mana ability with {t}",
            )
        )
        and f"tap it again for {keyword}" in rule
    ):
        return "mana"
    if (
        rule.startswith("when calculating a spell's total cost")
        and f"{keyword} applies after" in rule
    ):
        return "tax"
    if rule.startswith(
        "when using " + keyword + " to cast a spell with {x}"
    ) and "{X}" in card.get("mana_cost", ""):
        return "x"
    if rule.startswith("improvise doesn't change a spell's mana cost"):
        return "value"
    if rule.startswith("improvise can't pay for {"):
        return "generic_only"
    if rule.startswith(
        "improvise can't be used to pay for anything other than the cost of casting"
    ):
        return "casting_only"
    if rule.startswith("tapping a multicolored creature using convoke will pay for"):
        return "colors"
    if rule.startswith(
        "tapping an untapped creature that's attacking or blocking to convoke"
    ):
        return "combat"
    if rule.startswith("you can tap any untapped creature you control to convoke"):
        return "fresh"
