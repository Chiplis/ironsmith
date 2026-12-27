"""Subtype choice, characteristic-defining abilities and artifact payments."""


def select(row, card):
    text = row["comment"].replace("’", "'")
    line = card.get("type_line", "")
    oracle = card.get("oracle_text", "")
    if (text.startswith("Kindred is a card type that allows noncreature cards")
            and line.startswith("Kindred ") and " — " in line):
        return "kindred:" + line.split(" — ")[1]
    if text.startswith("Spacecraft is an artifact type with no special meaning.") and "Spacecraft" in line:
        return "spacecraft"
    if text.startswith("Vehicle is an artifact type, not a creature type.") and line.endswith(" — Vehicle"):
        return "vehicle"
    if "Time Lord" in line:
        if text.startswith('Unlike other creature types in Magic that are each only one word,'):
            return "time-lord"
        if text.startswith('Neither "Time" nor "Lord" are creature types.'):
            return "time-parts"
        if text == "If an effect instructs you to choose a creature type, you may choose Time Lord.":
            return "time-choose"
    if text.startswith("Outlaw is not a creature type."):
        return "outlaw"
    if any(part.startswith("Changeling") for part in oracle.splitlines()):
        if text.startswith("Changeling is a characteristic-defining ability."):
            return "changeling-zones"
        if "Creature" in line:
            if text.startswith("If an effect causes a creature with changeling to lose all abilities,"):
                return "changeling-remove"
            if text.startswith("If an effect causes a creature with changeling to become a new creature type,"):
                return "changeling-replace"
            if text.startswith("The subtype Shapeshifter that appears on the type line"):
                return "changeling-types"
    for kind in ("Food", "Clue", "Treasure", "Blood", "Junk"):
        if text.startswith(f"{kind} is an artifact type. Even though it appears"):
            return "choice:" + kind
        if text.startswith(f"If an effect refers to a {kind}, it means any {kind} artifact, not just a "):
            if "will trigger" not in text and "you can tap" not in text:
                return "any:" + kind
        if text.startswith((f"You can't sacrifice a {kind} to pay multiple costs.",
                            f"You can't sacrifice a {kind} token to pay multiple costs.",
                            f"You can't sacrifice a {kind} to activate its own ability and also")):
            return "payment:" + kind
    if text.startswith("If an effect refers to a Blood token, it means any artifact token with the subtype Blood"):
        return "multi:Blood"
    if text.startswith('Some abilities trigger "whenever you sacrifice a Clue"'):
        return "watch:Clue"
    if text.startswith('Some triggered abilities trigger "whenever you sacrifice a Blood token.'):
        return "watch:Blood"
    return None
