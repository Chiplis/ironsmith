"""Siege defeat and copy interactions, planeswalkers, and empower Jace."""


def select(row, card):
    r = row["comment"].replace("’", "'").lower()
    front = (card.get("card_faces") or [card])[0]
    typ = front.get("type_line", "")
    if "Battle — Siege" in typ:
        for prefix, scenario in (
            ("if a non-battle permanent that is already on the battlefield become a copy of a siege", "copy_zero"),
            ("if a permanent that is represented by a transforming double-faced card becomes a copy of a siege", "copy_transform"),
            ("if a token or a card that isn't represented by a transforming double-faced card becomes a copy of a siege", "copy_single"),
            ("sieges each have an intrinsic triggered ability.", "defeat"),
        ):
            if r.startswith(prefix):
                return scenario
    if r.startswith("to empower jace n, if you don't control a jace planeswalker token"):
        return "shared:create"
    if r.startswith("if you control a jace planeswalker token, you can't choose to create"):
        return "shared:reuse"
    if r.startswith("empower jace won't let you put loyalty counters on nontoken"):
        return "shared:copy"
    if r.startswith(("only one loyalty ability of each planeswalker may be activated per turn",
                     "you can activate one loyalty ability of each planeswalker you control during each of your turns")):
        return "grant_aura" if "Aura" in typ else "grant"
    if r.startswith("if a planeswalker you control has zero loyalty counters while you control sanctum lurker"):
        return "zero"
    if len(card.get("card_faces", [])) == 2 and "Planeswalker" in card["card_faces"][1]["type_line"]:
        if r.startswith("a magic origins planeswalker that enters"):
            return "back_entry"
        if r.startswith("in some rare cases, a spell or ability may cause one of these five cards to transform"):
            return "in_place"
        if r.startswith("you can activate one of the planeswalker's loyalty abilities the turn it enters"):
            return "back_timing"
    if r == "damage from a source with infect affects planeswalkers normally.":
        if "Creature" in typ and any(line.startswith("Infect") for line in front.get("oracle_text", "").splitlines()):
            return "infect"
    if "Planeswalker" in typ and r.startswith(("loyalty abilities can't be mana abilities.", "because it's a loyalty ability,")) and "mana abilit" in r:
        return "loyalty_mana"
    return None
