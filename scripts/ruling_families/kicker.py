"""Kicker receipts, announcement limits, and copying a spell versus a permanent."""

_PAID = '''If a spell's kicker cost was paid, the spell is "kicked."'''
_ONCE = "The kicker ability doesn't let you pay a kicker cost more than once."
_STACK = "If you copy a kicked spell on the stack, the copy is also kicked."
_STACK_PERMANENT = _STACK + (
    " If the copied spell is a permanent spell, the token the copy of that spell"
    " becomes when it enters is also kicked."
)
_COPY = "If a card or token enters as a copy of a permanent, the new permanent isn't kicked, even if the original was."
_DIRECT = "If you put a permanent with a kicker ability onto the battlefield without casting it, you can't kick it."
_CHRONICLER = (
    '"A kicker ability" includes the multikicker variant, which doesn\'t appear in Zendikar Rising.'
    " If you cast a spell with multikicker, the first ability will trigger only once, no matter how many times you kicked the spell."
)


def select(row, card):
    text = row["comment"]
    if card["name"] == "Coralhelm Chronicler" and text in (_PAID, _CHRONICLER):
        return "observer" if text == _PAID else "multi_observer"
    if text not in (_PAID, _ONCE, _STACK, _STACK_PERMANENT, _COPY, _DIRECT):
        return None
    lines = card.get("oracle_text", "").splitlines()
    multi = any(line.startswith("Multikicker ") for line in lines)
    if not multi and not any(line.startswith(("Kicker ", "Kicker—")) for line in lines):
        return None
    if text == _PAID:
        return "multi_paid" if multi else "paid"
    if text == _ONCE:
        # The ordinary kicker limit does not describe multikicker.
        return None if multi else "once"
    types = card["type_line"].split()
    permanent = not ("Instant" in types or "Sorcery" in types)
    # Aura resolution and direct entry need an enchanted object.
    if "Aura" in types:
        return None
    if text in (_STACK, _STACK_PERMANENT):
        return "stack_permanent" if permanent else "stack_spell"
    if permanent:
        return "token_copy" if text == _COPY else "uncast"
    return None
