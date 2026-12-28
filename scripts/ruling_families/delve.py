"""Announcement constraints, alternative prices and spend-based effects."""

from . import kicker


def select(row, card):
    t = row["comment"].lower().replace("’", "'")
    if card["name"] in ("Comet Storm", "Strength of the Tajuru") and "you're kicking the spell twice." in t:
        return "double_kick"
    if t in (kicker._ONCE.lower(), kicker._DIRECT.lower()):
        if not kicker.select(row, card):
            return "shared:once" if t == kicker._ONCE.lower() else "shared:uncast"
    if t.startswith("because delve isn't an alternative cost,"):
        return "delve_flashback"
    if t.startswith("you can exile cards to pay only for generic mana,") and "delve" in t:
        return "delve_limit"
    if t.startswith("a card with a splice ability can't be spliced onto itself"):
        return "splice_self"
    if t.startswith("you reveal all cards you intend to splice at the same time. each individual card can be spliced only once"):
        return "splice_once"
    if t.startswith("some cards have additional effects for each {s} spent to cast them."):
        return "shared:snow"
    if t.startswith("if you cast a spell with converge without spending any mana"):
        return "no_colors"
    if t.startswith("the maximum number of colors of mana you can spend to cast a spell is five.") and "converge" in t:
        return "five_colors"
    if t.startswith("if a spell with a converge ability is copied, no mana"):
        return "copy_colors"
    if t.startswith("unless a spell or ability allows you to, you can't choose to pay more mana for a spell with a converge"):
        return "shared:reduction"
    if t.startswith("if there are any alternative or additional costs to cast a spell with a converge"):
        return "shared:tax"
    if t.startswith("bargain means ") and "sacrifice an artifact, enchantment, or token" in t:
        return "sacrifice"
    if t.startswith("bargain represents an optional additional cost."):
        return "bargained"
    if t.startswith("you may sacrifice only one artifact, enchantment, or token to pay a spell's bargain cost"):
        return "bargain_once"
    if t.startswith("if you copy a bargained spell, the copy is also bargained"):
        return "bargain_copy"
    if t.startswith("you may sacrifice only one creature to pay a spell's casualty cost") and card.get("oracle_text", "").startswith("Casualty "):
        return "casualty_once"
