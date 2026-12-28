"""Awaken's two sets of targets, names, land entry and mana provenance."""
import re

NAMES = {
    "Astute Terraformer": "ability", "Suus Mahna Practitioner": "ability",
    "Fungal Colossus": "cost", "Cloak and Phaser": "cost",
    "Awakened Amalgam": "power", "Captain Pike, Fullness of Time": "power",
    "Lt. Arex, Ever-Adapting": "power", "The Traveler": "power",
    "Christine Chapel, Combat Medic": "life", "Species 8472": "life",
    "All-Fates Scroll": "draw", "Deep Space Scan": "draw", "Branching Timeline": "put",
    "Pah-Wraith": "pump", "The Destruction of Praxis": "shrink",
    "Excalbian Gamemaster": "officers", "Emil, Vastlands Roamer": "fractal",
    "Lieutenant Nyota Uhura": "exile", "Ensign Pavel Chekov": "exile",
}
TYPES = r"Plains|Island|Swamp|Mountain|Forest"


def select(row, card):
    n = row["card"]
    r = row["comment"].lower().replace("’", "'")
    front = (card.get("card_faces") or [card])[0]
    text = front.get("oracle_text", "")
    m = re.search(r"Awaken (\d+)—", text)
    if m:
        targeted = "target" in text.split("Awaken ")[0].lower()
        if r.startswith("you can cast a spell with awaken for its mana cost"):
            key = "both"
        elif r.startswith("if the non-awaken part of the spell requires a target"):
            key = "slots"
        elif r.startswith("if the non-awaken part of the spell doesn't require a target") and not targeted:
            key = "fizzle"
        elif r.startswith("if a spell with awaken has multiple targets") and targeted:
            key = "partial"
        else:
            return None
        return key + ":" + m[1]
    if r.startswith("to determine the number of differently named lands you control,") and n in NAMES:
        return "names:" + NAMES[n]
    if n == "Prismatic Geoscope" and ("mana" in r or "basic land type" in r):
        return "geoscope"
    if n == "Imperiosaur" and "basic land" in r:
        return "source"
    if r.startswith("previously, permanents with hideaway entered") and "Hideaway " in text:
        return "hideaway:tapped" if "enters tapped" in text else "hideaway:untapped"
    if "Land" not in front.get("type_line", ""):
        return None
    if r.startswith("if this land enters at the same time as a planeswalker"):
        return "batch:walker"
    if r.startswith("the legendary creature must already be on the battlefield as the land enters"):
        return "batch:legend"
    if r.startswith("if this land enters the battlefield at the same time as any number of lands your opponents"):
        return "batch:foe"
    if r.startswith("if one of these lands is entering at the same time as a") and "shock land" in r:
        return "batch:shock"
    if r.startswith("if one of these lands is your first, second, or third land"):
        return "batch:fast"
    if "if you control two or more other lands, this land enters tapped" in text.lower() and "at the same time" in r:
        return "batch:cave"
    if "enters tapped unless you control" in text and r.startswith((
        "you must already control", "as this is entering, it checks for lands",
        "as these lands are entering", "if another effect puts these lands onto the battlefield tapped",
    )):
        match = re.search(TYPES, text)
        if match:
            return ("three:" if "three or more other" in text else "one:") + match[0]
    if "you may reveal" in text and "this land enters tapped" in text:
        match = re.search(TYPES, text)
        if not match:
            return None
        if "entering the battlefield from your hand at the same time" in r:
            return "showbatch:" + match[0]
        if r.startswith(("you may reveal any land card", "if an effect instructs you to put", "lands don't have a subtype just because")):
            return "show:" + match[0]
    return None
