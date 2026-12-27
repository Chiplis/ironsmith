"""Two-commander rulings whose in-game consequences can be tested after designation."""


def select(row, card):
    text = row["comment"].replace("’", "'")
    if "Legendary" not in card.get("type_line", "") or card.get("layout") != "normal":
        return None
    if text.startswith("An effect that checks whether you control your commander is satisfied if you control one or both of your two commanders."):
        return "control"
    if text.startswith("If something refers to your commander while you have two commanders,") and "Command Beacon" in text:
        return "beacon"
    if text.startswith("Once the game begins, your two commanders are tracked separately.") and "21 " in text and "{2}" in text:
        return "tax-beacon" if "Command Beacon" in text else "tax"
    if text.startswith("If your commander loses the choose a Background ability or stops being a Background"):
        return "designation"
    if text.startswith("To have two commanders, both must have") and "cease to be your commander" in text:
        return "designation"
    if text.startswith("If a card refers to a commander creature you own, a Background won't usually be counted"):
        return "background"
    if text.startswith("If your Commander deck has two commanders,") and "combined color identities" in text:
        return "identity:" + "".join(card["color_identity"])
    return None
