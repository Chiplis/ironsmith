"""Speed, exhaust activations, and Class level bars."""
_PUNCTUATION = str.maketrans("’“”", "'\"\"")


def select(row, card):
    text = " ".join(row["comment"].translate(_PUNCTUATION).split())
    front = (card.get("card_faces") or [card])[0]
    oracle = front.get("oracle_text", "")
    if "Start your engines!" in oracle:
        if text.startswith("Start your engines! isn't a triggered ability."):
            return "control"
        if text.startswith("If an effect needs to know what a player's speed is"):
            return "read"
        if text.startswith("Each player tracks their speed (or lack thereof) separately."):
            return "independent"
        if text.startswith("Your speed doesn't change until a spell or ability says so"):
            return "retain"
        if text == 'A player "has max speed" if their speed is 4.':
            return "cap"
        if text.startswith('"Max speed — [ability]" means'):
            return "shared:max"
    if text.startswith("If an ability triggers whenever you activate an exhaust ability,"):
        return "shared:trigger_order"
    if text.startswith(("If an exhaust ability of a permanent is activated, and then that permanent leaves",
                        "Exhaust abilities can be activated any time")):
        # The generic timing ruling does not supersede "only during your turn".
        mode = "reset" if text.startswith("If ") else "timing"
        if "Exhaust —" not in oracle:
            return "shared:" + mode
        return mode
    if "Class" not in front.get("type_line", ""):
        return None
    if text.startswith(("There's no restriction on how many Class permanents you can control",
                        "You can multiclass or even control multiple Class enchantments")):
        return "class_independent"
    if text.startswith(("You can't activate the first level ability of a Class",
                        "You can't activate an ability that advances a Class",
                        "Class cards have multiple text box sections.")):
        return "class_bars"
    if text.startswith(("Gaining a level is a normal activated ability.",
                        "An ability that advances a Class to a higher level is a normal activated ability.")):
        return "class_stack"
    if text.startswith(("Gaining a level won't remove abilities", "Each Class starts with only the first",
                        "Each Class starts at level 1", "Each Class has five abilities.")):
        return "shared:class_sections"
    return None
