"""Converting, transformed casting, previous-turn werewolves and meld."""
import re


def select(row, card):
    t = row["comment"].replace("’", "'")
    if card.get("layout") == "meld":
        for start, key in (
            ("While a meld card is in any zone", "zones"),
            ("While a melded permanent is on the battlefield", "result"),
            ("When two cards are exiled and melded", "new"),
            ("When a pair of cards are melded", "depart"),
            ("When two cards (for example, Fang", "depart"),
            ("The mana value of a melded permanent is the sum", "value"),
            ("Note that the permanent represented by the combined back faces", "color"),
            ("Only two cards belonging to the same meld pair", "invalid"),
            ("One card in each pair of meld cards", "choose"),
            ("If an effect moves a melded permanent to a new zone", "blink"),
        ):
            if t.startswith(start):
                return "meld:" + key
        return None
    faces = card.get("card_faces", [])
    if len(faces) != 2 or card.get("layout") not in {"transform", "modal_dfc"}:
        return None
    if t.startswith("To trigger the Werewolf's back face's transform"):
        return "wolf:back"
    if t.startswith("The abilities that transform a Werewolf back and forth"):
        return "wolf:both"
    if t.startswith("While a double-faced card isn't on the"):
        return "dfc:zones"
    if t.startswith("Each face of a double-faced card has its own set of characteristics"):
        return "dfc:faces"
    if t.startswith("A double-faced card enters the battlefield with its front face up by default"):
        return "dfc:entry"
    if faces[1].get("color_indicator") and t.startswith("The back face of a nonmodal double-faced card usually has a color indicator"):
        return "dfc:color"
    if row["id"] == 6702:
        return "modular"
    if t.startswith("Any triggered ability of another card that triggers whenever a permanent transforms"):
        return "trigger"
    if t.startswith("Converting a permanent doesn't affect any Auras"):
        return "persist"
    if t.startswith('"Living metal" means'):
        return "metal"
    if t.startswith("If a static ability of another permanent applies only to noncreature permanents") and "living metal" in t:
        return "march"
    printed = re.search(r"^(More Than Meets the Eye|Disturb) ((?:\{[0-9WUBRG]+\})+)",
                        faces[0].get("oracle_text", ""), re.M | re.I)
    if not printed:
        return None
    kind = "disturb" if printed[1].lower() == "disturb" else "convert"
    for start, key in (
        ("A spell cast this way enters the battlefield with its back face up", "enter"),
        ("If you copy a permanent spell cast this way", "copy"),
        ("Disturb is found only on the front faces", "front"),
        ("When you cast a spell using its More Than Meets the Eye ability", "stack"),
        ('"More Than Meets the Eye [cost]" means', "grant"),
        ("The cost is an alternative cost, so it can't be combined", "cost"),
    ):
        if t.startswith(start):
            return ":".join((kind, key, printed[2].replace("{", "").replace("}", "")))
