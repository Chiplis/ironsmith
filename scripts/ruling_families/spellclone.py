"""Copy checks. representative_* tests the stated CR 707.10 invariant
with a witness spell, not the named card's means of creating the copy.
"""


def select(row, card):
    r = row["comment"].strip().lower().translate(str.maketrans("’“”", "'\"\""))
    front = (card.get("card_faces") or [card])[0]
    t = front.get("oracle_text", "").lower()
    # The single-trigger fixture excludes permanent-based trigger doublers.
    if "magecraft" in t and "whenever you cast or copy" in t and "additional time" not in t:
        if r.startswith(("each magecraft ability has a different effect", "if an effect creates a copy of an instant or sorcery spell, this will also cause the magecraft")):
            return "magecraft"
        if r.startswith("if an effect creates multiple copies of an instant or sorcery spell, magecraft abilities trigger once"):
            return "magecraft_multiple"
    if "heroic" in t and "Creature" in front.get("type_line", "") and r.startswith("heroic abilities won't trigger when a copy of a spell is created on the stack"):
        return "heroic"
    if card.get("layout") == "split" and r.startswith("if you copy a spell that's half of a split card"):
        return "split_half"
    if r.startswith("if a spell with a converge ability is copied") and "converge" in t:
        return "converge"
    if r.startswith("if you copy a spell that has an adamant ability") and "adamant" in t:
        return "adamant"
    if r.startswith("if an effect copies a spell with an addendum ability") and "addendum" in t:
        return "addendum"
    if r.startswith("a copy of a spell can be countered like any other spell") and "countering a spell with storm" in r and any(line.startswith("storm") for line in t.splitlines()):
        return "independent_counters"
    if r.startswith("if this spell is copied, the copy will have the same mode") and "choose one" in t:
        return "selected_mode"
    if r.startswith(("if a spell with spree is copied", "if a spell with tiered is copied")) and t.startswith(("spree", "tiered")):
        return "selected_mode"
    if r.startswith(("if a command is copied", "if a confluence is copied")) and "choose" in t:
        return "command_modes" if "command" in r else "confluence_modes"
    if r.startswith(("if the spell", "if the copied spell", "if a spell")) and "cop" in r:
        if "has an x whose value was determined as it was cast" in r and "same value of x" in r:
            return "representative_x"
        if "is modal" in r and "same mode" in r and "copy" in r:
            return "representative_modes"
    if r.startswith(("the copy will have the same targets as the spell", "if the spell has any targets, the copy will have the same targets", "if you copy a spell with targets, the copy will have the same targets", "if such a spell is copied", "if this spell is copied and the effect that copies")) and "you may change any number" in r:
        return "representative_targets"
    if r.startswith(("the controller of a copy can't choose to pay", "you can't choose to pay any", "the controller of a copied spell can't choose to pay")) and "costs" in r and "paid for the original spell are copied" in r and "for example" not in r and "ability" not in r:
        return "representative_costs"
    if r.startswith(("the copy is created on the stack", "the copy of the spell is created on the stack", "a copy of a spell is created on the stack")) and 'not "cast' in r and 'activated' not in r and len(r) < 248:
        return "representative_not_cast"
    if r.startswith("if you copy a spell, you control the copy. it will resolve before the original spell"):
        return "representative_controller"
    return None
