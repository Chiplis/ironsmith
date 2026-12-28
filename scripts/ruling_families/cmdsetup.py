"""Commander ownership, control, and simultaneous grants on the battlefield."""


def select(row, card):
    text = row["comment"].replace("’", "'")
    oracle = card.get("oracle_text", "")
    if text.startswith("If you control a Background that grants an ability to commander creatures you own"):
        if "Choose a Background" in oracle:
            return "background-recipients"
        if card["name"] == "Cultist of the Absolute":
            return "cultist"
    if text.startswith("The commander you control doesn't have to be your commander.") and (
            "If you control a commander as you cast this spell" in oracle):
        return "stolen-commander"
    if text.startswith(("Lieutenant abilities refer only to whether you control your commander",
                        "Lieutenant abilities apply only if your commander is on the battlefield",
                        "If you gain control of a creature with a lieutenant ability owned by another player",
                        "If you lose control of your commander, lieutenant abilities of creatures")):
        return "lieutenant"
    return None
