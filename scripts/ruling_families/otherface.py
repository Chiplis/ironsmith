"""Cards with alternate faces. Exclude Room doors and noncastable lands."""


def select(row, card):
    t = row["comment"].lower().replace("’", "'")
    faces = card.get("card_faces", [])
    layout = card.get("layout")
    if t.startswith("because you consider only the characteristics of a double-faced card's front face") and "delirium" in t:
        return "delirium" if len(faces) == 2 and layout == "transform" else "shared:delirium"
    if t == "the mana value of a double-faced card in your graveyard is always the mana value of the front face.":
        return "shared:dfc-value"
    if t.startswith("the mana value of a split card in the graveyard is the total"):
        return "shared:split-value"
    if t.startswith("if an effect refers to a card, spell, or permanent that has an adventure"):
        if len(faces) == 2 and "Adventure" in faces[1]["type_line"]:
            if "Land" not in faces[0]["type_line"]:
                return "adventure"
            return "adventure-land"
        return "shared:adventure"
    if len(faces) != 2:
        return None
    first, second = faces
    if layout == "modal_dfc":
        if t.startswith("a modal double-faced card can be transformed or be put onto the battlefield transformed"):
            return "transform"
        if all(f.get("mana_cost") and "Land" not in f["type_line"] for f in faces):
            if t.startswith("if an effect allows you to play a land or cast a spell from among"):
                return "group"
            if t.startswith("to determine whether it is legal to play a modal double-faced"):
                return "choice"
    if layout == "transform" and t.startswith(("each nonmodal double-faced card in this", "each transforming double-faced card in this")) and "other than the battlefield" in t:
        return "zones"
    if layout != "split" or "Room" in first["type_line"]:
        return None
    if t.startswith("all split cards have two card faces on a single card"):
        return "half"
    if "Aftermath" in second.get("oracle_text", ""):
        if first["name"] in {"Farm", "Failure", "Reduce", "Refuse"}:
            # First half needs combat or a spell on the stack.
            return None
        if t.startswith("split cards with aftermath have a new frame treatment"):
            return "frame"
        if t.startswith("if another effect allows you to cast a split card with aftermath from a graveyard"):
            return "grant"
        if t.startswith("if you cast the first half of a split card with aftermath during your turn"):
            return "priority"
    if t.startswith("if you cast a split card with fuse from your hand without paying") and "Fuse" in first["oracle_text"]:
        return "fuse"
