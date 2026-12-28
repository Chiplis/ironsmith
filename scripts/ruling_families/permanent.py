"""Object and spell classifications using actual subject abilities."""
import re

UNDER = {
    "Golgari Raiders": "counters", "Rhizome Lurcher": "counters",
    "Izoni, Thousand-Eyed": "tokens", "Kraul Foragers": "life",
    "Lotleth Giant": "damage", "Molderhulk": "cost",
    "Moodmark Painter": "pump", "Necrotic Wound": "shrink",
}
VIVID = {
    "Bloom Tender": "mana", "Explosive Prodigy": "damage",
    "Kithkeeper": "tokens", "Luminollusk": "life", "Rime Chill": "cost",
    "Shimmercreep": "drain", "Shinestriker": "draw", "Squawkroaster": "power",
    "Wildvine Pummeler": "cost", "Prismabasher": "pump", "Glister Bairn": "pump",
}


def select(row, card):
    r = row["comment"].lower().replace("’", "'").replace("“", '"').replace("”", '"')
    name = row["card"]
    front = (card.get("card_faces") or [card])[0]
    text = front.get("oracle_text", "")
    if r.startswith("a permanent is any object on the battlefield, including tokens and lands."):
        if "Ascend" in text:
            return "ascend"
        if "Storied" in text:
            return "storied"
    if r.startswith("emblems behave similarly to enchantments") or (
        r.startswith("the emblem created by") and "last ability is colorless" in r):
        return "emblem"
    if name.startswith("Opal ") and "opponent casts a creature spell" in text:
        if r.startswith(("it changes into a creature even", "changes into a creature even")):
            return "cast:countered"
        if r.startswith(("it triggers when the spell is cast", "when it turns into a creature", "after the triggered ability resolves")):
            return "cast:transform"
        if r.startswith("when it turns into an enchantment"):
            return "cast:revert"
    if r.startswith(('a "creature spell" is any spell with the', 'a noncreature spell is a spell that')):
        if "Counter target" in text:
            return "counter:non" if "noncreature" in text else "counter:creature"
        if name in {"Grid Monitor", "Steel Golem", "Brand of Ill Omen"}:
            return "ban"
        if name == "Feroz's Ban":
            return "tax"
        if "Whenever" in text or "When you cast" in text or "When an opponent casts" in text:
            return "cast:non" if name.startswith("Kambal") else "cast:creature"
    if r.startswith("a permanent card is "):
        if "target permanent card" in text and name not in {"Planewide Celebration", "Verdant Confluence"}:
            return "target:permanent"
        if name in {"Genesis Wave", "Wargate", "Planar Bridge", "Primal Surge", "Bond of Flourishing", "Acolyte of Affliction"}:
            return "find"
    if r.startswith("if an effect refers to a") and "[subtype]" in r:
        if name in {"Kinjalli's Caller", "Otepec Huntmaster", "Knight of the Stampede"}:
            return "discount"
        if name in {"Deeproot Waters", "Worthy Knight"}:
            return "cast:Merfolk" if name == "Deeproot Waters" else "cast:Knight"
        if name == "Atzocan Seer":
            return "target:Dinosaur"
        if name in {"Goblin Matron", "Goblin Ringleader", "Commune with Dinosaurs", "Priest of the Wakening Sun"}:
            return "search:Goblin" if "Goblin" in name else "search:Dinosaur"
        if name.startswith("Forerunner of"):
            return "search:" + re.search(r"for a (\w+) card", text)[1]
        if "As an additional cost to cast this spell" in text:
            m = re.search(r"(?:behold|reveal) an? (Kithkin|Elf|Elemental|Pirate|Merfolk|Vampire|Dinosaur|Goblin|Dragon)(?: card from your hand)? (?:and exile it|or pay)", text)
            if m and "target" not in text.lower():
                return "reveal:" + m[1] + ":" + front["mana_cost"][-2]
    if r.startswith("because tokens aren't cards, they never count for undergrowth") and name in UNDER:
        return "under:" + UNDER[name]
    if r.startswith("lands are normally colorless permanents") and name in VIVID:
        return "vivid:" + VIVID[name]
    if r.startswith("if the creature type of a sliver changes") and name in {
        "Brood Sliver", "Essence Sliver", "Synapse Sliver", "Toxin Sliver", "Shifting Sliver", "Sidewinder Sliver",
    }:
        return "sliver"
    if r.startswith("you can't choose multiple creature types,") and name != "New Blood":
        return "choose"
    if r.startswith("like most lands, each land in this cycle is colorless."):
        return "pain"
    return None
