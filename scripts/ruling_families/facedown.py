"""Face-down rules. Generic reminders exercise the shared mechanic directly."""

import re


def select(row, card):
    text = row["comment"].replace("’", "'").lower()
    if not any(word in text for word in ("face down", "face-down", "face up", "manifest dread")):
        return None
    for prefix, case in (
        ("because the permanent is on the battlefield both before and after it's turned face up", "no_entry"),
        ("turning a permanent face up or face down doesn't change whether", "tap"),
        ("a permanent that turns face up or face down changes characteristics but is otherwise the same permanent", "identity"),
        ("because face-down creatures don't have", "nameless"),
        ("at any time, you can look at a face-down", "privacy"),
        ("if a face-down spell leaves the stack and goes to any zone", "reveal_stack"),
        ("if a face-down permanent leaves the battlefield, you must reveal", "reveal"),
        ("if a face-down permanent you control leaves the battlefield, you must reveal", "reveal"),
        ("if something tries to turn a face-down instant or sorcery card on the battlefield face up", "instant"),
        ("there are no cards in the fate reforged set that would turn a face-down instant", "instant"),
        ("the face-down permanent is a 2/2 creature with no name, mana cost, creature types, or abilities", "form"),
        ("if your library contains only one card when you manifest dread", "dread_short"),
        ("some cards in the duskmourn release have abilities that trigger \"whenever you manifest dread", "dread_event"),
        ("to manifest dread, look at the top two cards of your library", "dread"),
        ("players may turn face-down creatures face up while a spell with split second is on the stack", "split_second"),
        ("if a face-down creature loses its abilities, it can't be turned face up with a disguise", "lost"),
        ("unlike a face-down creature that was cast using", "printed_lost"),
        ("if a manifested creature would have", "alternate"),
        ("if a cloaked creature would have disguise", "alternate_cloak"),
        ("any time you have priority, you may turn a manifested", "printed"),
    ):
        if text.startswith(prefix):
            return case
    oracle = card.get("oracle_text", "")
    m = re.search(r"^(Megamorph|Morph|Disguise) (\{[WUBRG0-9]+\})+", oracle, re.M)
    if text.startswith("the face-down spell has no mana cost and") and re.search(r"^(Morph|Disguise)\b", oracle, re.M):
        return "cast"
    if m:
        key = m.group(1).lower()
        if text.startswith(("morph lets you cast", "a disguise ability lets you cast", "any time you have priority, you may turn the face-down creature face up", "turning a face-down creature with megamorph face up and putting")):
            return key
        if text.startswith("if a face-down creature with megamorph is turned face up some other way"):
            return "mega_printed"
