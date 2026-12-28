"""Check turn-based actions, day/night, untap restrictions and extra-turn ordering."""


def select(row, card):
    text = row["comment"].translate(str.maketrans("’“”", "'\"\""))
    front = (card.get("card_faces") or [card])[0]
    oracle = front.get("oracle_text", "").lower()
    if "daybound" in oracle or "day" in oracle and "night" in oracle:
        if text.startswith("If it is day, and the active player of the previous turn cast no spells"):
            return "day"
        if text.startswith("If it is night, and the active player of the previous turn cast two or more spells"):
            return "night"
        if text.startswith("Before a player untaps their permanents during the untap step, the game checks"):
            return "boundary"
        if text.startswith("Day and night are designations that the game itself can have."):
            return "initial"
        if text.startswith("If a triggered ability triggers whenever day becomes night"):
            return "change"
    if "exert" in oracle:
        if text.startswith(("If an exerted creature is already untapped", "If an exerted permanent is already untapped")):
            return "shared:expiry"
        if text.startswith("If you gain control of another player's") and "and exert it" in text:
            return "shared:borrow"
        if text.startswith("You can't exert a creature unless an effect allows you to do so.") and "tap and freeze" in text:
            return "shared:freeze"
        if text.startswith("Some cards in the Hour of Devastation set let you exert a creature") and "multiple times" in text:
            return "shared:repeat"
    if "inspired" in oracle:
        if text.startswith("Inspired abilities don't trigger when the creature enters"):
            return "entry"
        if text.startswith("Inspired abilities trigger no matter how the creature becomes untapped"):
            return "untap"
        if text.startswith("If an inspired ability triggers during your untap step,"):
            return "upkeep"
    if text.startswith(('If multiple "extra turn" effects resolve', "If multiple extra turns")) and "most recently" in text:
        return "shared:reverse"
    if text.startswith(("You skip the next untap step that you are not skipping", "If more than one effect instructs a player to skip their next untap step")):
        return "shared:skip"
    if text.startswith(("If your untap step is somehow skipped as your next turn begins", "If the target player's untap step is somehow skipped")):
        return "shared:phased"
    if text.startswith(("If the targeted player skips their next turn,", "If a player who would be controlled skips their next turn,", "If the player affected by Sorin's third ability skips their next turn,")):
        return "shared:skip-control"
    if card["name"] == "Alirios, Enraptured":
        if text.startswith("Once you no longer control a Reflection,"):
            return "reflection"
        if text.startswith("Spells and abilities can untap Alirios"):
            return "outside"
    if card["name"] == "Heavy Arbalest" and text.startswith("The creature that doesn't untap during its controller's untap step"):
        return "equipped"
    return None
