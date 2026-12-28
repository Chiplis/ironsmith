"""Direct suspend cards only. Other cards may grant suspend without a hand action."""

import re


def select(row, card):
    rule = row["comment"].replace("’", "'").strip()
    if "suspend" not in rule.lower() and not rule.startswith(
        "If the spell requires any targets"
    ):
        return None
    oracle = card.get("oracle_text", "")
    match = re.search(r"^Suspend (\d+|X)\b", oracle, re.M)
    if not match:
        return None
    if rule == "Cards exiled with suspend are exiled face up.":
        return "face_up"
    if rule.startswith("Exiling a card with suspend isn't casting that card."):
        return "special"
    if rule.startswith(
        'If an effect refers to a "suspended card," that means a card that'
    ):
        return "status"
    if (
        rule.startswith(
            "If the second triggered ability is countered, the card can't be cast."
        )
        and "no longer suspended" in rule
    ):
        return "stifle_cast"
    if rule.startswith(
        "When the last time counter is removed, the second triggered ability of suspend"
    ):
        return "external"
    if rule.startswith(
        "Due to a recent rules change to suspend, you are no longer required"
    ):
        return "decline"
    if rule.startswith(
        "You can exile a card in your hand using suspend any time you could cast"
    ):
        instant = "Instant" in card["type_line"] or re.search(r"^Flash\b", oracle, re.M)
        return "instant" if instant else "sorcery"
    if (
        rule.startswith(
            "A creature cast using suspend will enter the battlefield with haste."
        )
        and "Creature" in card["type_line"]
        and not re.search(r"\bhaste\b", re.sub(r"\([^)]*\)", "", oracle), re.I)
    ):
        return "haste"
    if rule.startswith(
        "If the spell requires any targets, those targets are chosen when the spell is finally cast"
    ):
        if (
            re.search(
                r"\btarget (?:creature|player|opponent|nonland permanent|permanent|artifact|land)\b|\bany target\b",
                oracle,
                re.I,
            )
            and "Creature" not in card["type_line"]
        ):
            return "targets"
    if rule.startswith(
        "If this is suspended, then when the last time counter is removed from it, both"
    ):
        return "pair"
    # Extra upkeep triggers require separate choices; do not assume only one.
    if re.search(
        r"^at the beginning of (?:each|every|your) (?:player's )?upkeep",
        oracle,
        re.I | re.M,
    ):
        return None
    if rule.startswith(
        "If the first triggered ability of suspend (the one that removes time counters) is countered"
    ):
        return "stifle_tick"
    if rule.startswith("Suspend is a keyword that represents three abilities."):
        return "lifecycle:" + match.group(1)
