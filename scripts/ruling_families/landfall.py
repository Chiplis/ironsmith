"""Land entry, landfall trigger ordering, and constellation."""
def select(row, card):
    text = " ".join(row["comment"].replace("’", "'").split())
    front = (card.get("card_faces") or [card])[0]
    oracle = front.get("oracle_text", "")
    if "has two basic land types. It's not basic," in text:
        types = front["type_line"].removeprefix("Land — ").split()
        if len(types) == 2 and set(types) <= {"Plains", "Island", "Swamp", "Mountain", "Forest"}:
            return "dual:" + ",".join(types)
    if text == "If this land enters the battlefield and you control no other lands, its ability will force you to return it to your hand.":
        return "bounce"
    if text == "If an effect puts this land onto the battlefield tapped, you may pay 2 life, but it still enters tapped.":
        return "shock"
    if text.startswith("A constellation ability triggers whenever an enchantment enters the battlefield under your control for any reason.") and "Constellation" in oracle:
        return "constellation"
    if "Landfall — Whenever a land you control enters," not in oracle:
        return None
    grave = any(key in oracle for key in ("return this card from your graveyard", "if this card is in your graveyard"))
    if text == "A landfall ability triggers whenever a land you control enters for any reason. It triggers whenever you play a land, as well as whenever a spell or ability puts a land onto the battlefield under your control.":
        return "grave_entry" if grave else "entry"
    if text == "A landfall ability doesn't trigger if a permanent already on the battlefield becomes a land.":
        return "grave_change" if grave else "change"
    if not grave and text.replace("of the permanents", "of permanents").startswith(
        "Whenever a land you control enters, each landfall ability of permanents you control will trigger. You can put them on the stack in any order."
    ):
        return "order"
    return None
