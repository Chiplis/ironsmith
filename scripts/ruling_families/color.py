"""Use Scryfall's independent color, indicator and identity fields as expectations."""

import re

_DEVOID = {
    "A card with devoid is just colorless. It's not colorless and the colors of mana in its mana cost.": "devoid",
    "Devoid works in all zones, not just on the battlefield.": "zones",
    "If a card loses devoid, it will still be colorless.": "remove",
    "Other cards and abilities can give a card with devoid color.": "paint",
    "Other cards and abilities can give a card with devoid a color.": "paint",
    "Devoid doesn't affect the color identity of the card for the purposes of the Commander variant.": "identity",
}

_DEVOTION = {
    "Hybrid mana symbols, monocolored hybrid mana symbols, and Phyrexian mana symbols do count toward your devotion to their color(s).": "hybrid",
    "Mana symbols in the text boxes of permanents you control don't count toward your devotion to any color.": "text",
    "Colorless and generic mana symbols ({C}, {0}, {1}, {2}, {X}, and so on) in mana costs of permanents you control don't count toward your devotion to any color.": "generic",
    "Numeric mana symbols ({0}, {1}, and so on) in mana costs of permanents you control don't count toward your devotion to any color.": "generic",
    "If you put an Aura on an opponent's permanent, you still control the Aura, and mana symbols in its mana cost count towards your devotion.": "aura",
    "Your devotion to two colors is the number of mana symbols among mana costs of permanents you control that are the first color, the second, or both. If an effect counts your devotion to two colors, a hybrid symbol that is both of those colors is counted just once.": "pair",
}


def select(row, card):
    text = row["comment"].replace("’", "'")
    faces = card.get("card_faces", [])
    face = faces[0] if faces else card
    cost = face.get("mana_cost", "")
    colored = "".join(re.findall("[WUBRG]", cost))
    colors = "".join(face.get("colors", []))
    identity = "".join(card["color_identity"])
    spell = face["type_line"].startswith(("Instant", "Sorcery"))
    oracle = face.get("oracle_text", "")
    if "Devoid" in oracle and colored:
        for prefix, key in _DEVOID.items():
            if text.startswith(prefix):
                # Removing abilities from a permanent requires a permanent.
                if key in ("remove", "paint") and spell:
                    return None
                return f"{key}:{identity if key == 'identity' else colored}"
    if len(faces) == 2 and card["layout"] in ("modal_dfc", "transform"):
        if text.startswith("In the Commander variant, a double-faced card's color identity is determined by"):
            return f"both:{identity}"
        if text.startswith(("The back face of a nonmodal double-faced card usually has a color indicator",
                            "The back face of a transforming double-faced card usually has a color indicator")):
            if faces[1].get("color_indicator"):
                return "back:" + "".join(faces[1]["color_indicator"])
    if text.startswith("The only difference between a colored artifact and a colorless artifact is, obviously, its color.") and colors:
        return f"artifact:{colors}"
    if text.startswith("A card with Phyrexian mana symbols in its mana cost is each color") and "/P}" in cost:
        return f"phyrexian:{colored}"
    if text in _DEVOTION and "devotion" in oracle.lower():
        return f"{_DEVOTION[text]}:{colored}"
    if text.startswith("The type-changing ability that can make a God not be a creature functions only on the battlefield.") and "devotion" in oracle:
        return f"god:{colored}"
    if text.startswith(("The abilities are separate and cumulative. If another creature you control is both of the listed colors,",
                        "If the enchanted creature is both of the listed colors, it will get both bonuses.")) and len(colors) == 2:
        bonuses = re.findall(r"gets? \+(\d)/\+(\d)", oracle)
        if len(bonuses) == 2:
            total = "".join(str(sum(map(int, pair))) for pair in zip(*bonuses))
            return f"boost:{colors}{total}"
    return None
