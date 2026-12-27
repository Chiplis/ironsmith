"""Printed, fixed-mana flashback with an independently derived payment budget."""

import re

_RULES = {
    "A spell cast using flashback will always be exiled afterward, whether it resolves, is countered, or leaves the stack in some other way.": "exit",
    "You can cast a spell using flashback even if it was somehow put into your graveyard without having been cast.": "uncast",
    "You must still follow any timing restrictions and permissions, including those based on the card's type. For instance, you can cast a sorcery using flashback only when you could normally cast a sorcery.": "timing",
    "If a card with flashback is put into your graveyard during your turn, you can cast it if it's legal to do so before any other player can take any actions.": "priority",
}
for condition in ("", " if the resulting spell is an instant or sorcery spell"):
    _RULES[
        f'"Flashback [cost]" means "You may cast this card from your graveyard{condition} '
        'by paying [cost] rather than paying its mana cost" and "If the flashback cost '
        'was paid, exile this card instead of putting it anywhere else any time it would leave the stack."'
    ] = "payment"


def select(row, card):
    rule = _RULES.get(row["comment"].strip().translate(str.maketrans("’“”", "'\"\"")))
    if not rule or not card.get("type_line", "").startswith(("Instant", "Sorcery")):
        return None
    text = card.get("oracle_text", "")
    # The fixture has a clear stack, no combatants and no additional-cost prompts.
    if any(term in text for term in (
        "target attacking or blocking", "Counter target spell",
        "Copy target instant or sorcery spell", "As an additional cost",
    )):
        return None
    cost = re.search(r"^Flashback ((?:\{(?:\d+|[WUBRG])\})+)(?=[. ]|$)", text, re.M)
    if not cost:
        return None
    mana = "".join(
        "C" * int(pip) if pip.isdigit() else pip
        for pip in re.findall(r"\{([^}]+)\}", cost[1])
    )
    if not mana:
        return None
    kind = "i" if card["type_line"].startswith("Instant") else "s"
    return f"{rule}:{kind}:{mana}"
