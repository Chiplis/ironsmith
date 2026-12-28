"""Expected prototype characteristics from the independent card snapshot."""
import re

_RULES = {
    "A prototype card is a colorless card in every zone": "zones",
    "Casting a prototyped spell isn't the same": "free",
    "If an effect copies a prototyped spell": "copy",
    "Regardless of how it was cast, a prototype card": "compare",
    "The prototype ability functions in any zone": "graveyard",
    "When cast as a prototyped spell, that spell has": "leaving",
    "When casting a prototyped spell, use only": "permission",
    "When casting Frogmyr Enforcer prototyped": "affinity",
}


def select(row, card):
    text = row["comment"].replace("’", "'")
    if text == "X is 0 when determining the mana value of a card in your graveyard." and card["name"] in {
        "Aven Heartstabber", "Snooping Newsie", "Syndicate Infiltrator", "Graveyard Shift",
        "Oskar, Rubbish Reclaimer", "Tainted Indulgence", "Sewer Crocodile",
    }:
        return "grave-x"
    if text.endswith("doesn't have a mana ability. It doesn't tap for colorless mana."):
        return "no-mana"
    if text.startswith("The colors of mana are white, blue, black, red, and green.") and "an opponent controls could produce colorless mana" in text:
        return "colors-only"
    if card["layout"] != "prototype":
        return None
    kind = next((v for k, v in _RULES.items() if text.startswith(k)), None)
    if not kind:
        return None
    m = re.search(r"Prototype \{(\d+)\}((?:\{[WUBRG]\})+) — (\d+)/(\d+)", card["oracle_text"])
    if m:
        generic, pips, p, t = m.groups()
        colors = re.sub(r"[{}]", "", pips)
        if len(set(colors)) == 1:
            return ":".join((kind, str(int(card["cmc"])), card["power"], card["toughness"],
                             generic, colors, p, t))
    return None
