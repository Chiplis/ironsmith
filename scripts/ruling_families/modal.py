"""Double-faced cards, excluding mana value, color identity and Prepare."""


def select(row, card):
    text = row["comment"].strip().replace("’", "'")
    faces = card.get("card_faces", [])
    if len(faces) != 2 or "mana value" in text or "color identity" in text:
        return None
    front, back = faces
    if card["layout"] == "modal_dfc":
        if text.startswith("A modal double-faced card can't be transformed"):
            return "no-transform"
        if text.startswith("If an effect instructs a player to choose a card name, the name of either face"):
            return "names"
        if text.startswith(("If an effect puts a double-faced card onto the battlefield",
                            "If an effect allows you to put a card with particular characteristics onto the battlefield")):
            return "ordinary"
        if "Land" in back["type_line"]:
            if text.startswith("If an effect allows you to play a land or cast a spell from among a group"):
                return "land-grant"
            if text.startswith("If an effect allows you to play a specific modal double-faced card"):
                return "play-grant"
            if text.startswith("To determine whether it is legal to play a modal double-faced card"):
                return "land-turn"
    if card["layout"] != "transform":
        return None
    if "Daybound" in front.get("oracle_text", ""):
        if text.startswith("If it is night, permanents with daybound that enter"):
            return "night-enter"
        if text.startswith("If you cast a spell with daybound during night"):
            return "night-stack"
        if text.startswith(("Double-faced permanents with daybound transform",
                            "Permanents with daybound and nightbound can't transform",
                            "Day and night are designations that the game itself")):
            return "day-cycle"
        return None
    # Aura attachment and spells on the back need different entry setups.
    if any(s in face["type_line"] for face in faces for s in ("Instant", "Sorcery", "Aura")):
        return None
    if text.startswith(("A nonmodal double-faced card enters with its front face up",
                        "A transforming double-faced card enters the battlefield with its front face up")):
        return "both-entries"
    if text.startswith(("If you are instructed to put a card that isn't a double-faced card onto the battlefield transformed",
                        "If a card that isn't a transforming double-faced card becomes a copy of a card with craft",
                        "If a card that isn't a double-faced card becomes a copy of a card with craft")):
        return "single-entry"
    if text.startswith(("Each face of a nonmodal double-faced card has its own set",
                        "Each face of a transforming double-faced card has its own set",
                        "Each nonmodal double-faced card in this release is cast face up",
                        "Each transforming double-faced card in this set is cast face up")):
        return "faces"
    if text.startswith("A token that is created as a copy of a double-faced permanent"):
        return "token"
    if text.startswith(("The convert keyword action functions the same way",
                        "Similarly, an ability of another card that instructs you to")) and "convert" in text:
        return "convert"
    return None
