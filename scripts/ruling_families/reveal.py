"""Private and public visibility, hand payments, draw steps and ordering."""
import re

_LOOT = {"Academy Wall", "Benthic Biomancer", "Bonded Fetch", "Coralhelm Chronicler",
         "Erratic Visionary", "Facet Reader", "Jalum Tome", "Jeskai Elder", "Kasmina, Enigmatic Mentor",
         "Looter il-Kor", "Merfolk Looter", "Murder of Crows", "Obsessive Stitcher",
         "Pollywog Symbiote", "Riddlesmith", "Sage of the Falls", "Teferi's Protege",
         "Teferi's Tutelage", "Teferi, Master of Time", "The Royal Scions", "Tomebound Lich",
         "Windrider Wizard"}


def select(row, card):
    t = row["comment"].lower().replace("’", "'")
    n = row["card"]
    oracle = card.get("oracle_text", "").lower()
    if t.startswith("if you target yourself with this spell, you must reveal your entire hand"):
        return "self"
    if n == "Encroach" and t.startswith("you choose a land card"):
        return "self"
    if t.startswith("you must discard exactly one") and "as an additional cost to cast this spell, discard a" in oracle:
        return "pay"
    if t.startswith(("if a card in your hand is already revealed", "if a cost to cast a spell includes revealing a card")):
        m = re.search(r"as an additional cost to cast this spell, (?:you may )?behold an? (dragon|kithkin|elemental|elf|merfolk|goblin)", oracle)
        if m and ("and exile it" not in oracle or "already revealed" in t):
            return "behold:" + m[1]
    if n in _LOOT and ("you draw a card and discard a card" in t or "drawing a card and discarding a card" in t):
        return "loot"
    if n in {"Anvil of Bogardan", "Font of Mythos", "Howling Mine", "Malignant Growth", "Righteous Authority", "Rites of Flourishing", "Spiteful Visions"}:
        if t.startswith("the triggered ability is put onto the stack after you have"):
            return "draw"
        if n == "Howling Mine" and t.startswith(("if howling mine leaves", "it does not trigger", "the additional draw")):
            return "mine"
        if n == "Anvil of Bogardan" and t.startswith("if there are two anvils"):
            return "two"
        if n == "Spiteful Visions" and "any time any player draws" in t:
            return "visions"
    if n == "Thought Scour" and t.startswith("follow the instructions in the order"):
        return "mill"
    if t.startswith("you perform the actions stated on a card in sequence."):
        if n in {"Fated Retribution", "Dissolve", "Stymied Hopes", "Fated Return", "Glimpse the Sun God", "Sea God's Revenge"}:
            return "sequence"
        if n in {"Aqueous Form","Battlewise Hoplite","Chorus of the Tides","Citywatch Sphinx",
                 "Doom Whisperer","Nightveil Sprite","Prescient Chimera","Prognostic Sphinx",
                 "Reaper of the Wilds","Stormcaller of Keranos","Thassa, God of the Sea"}:
            m = re.search(r"(scry|surveil) (\d+)", oracle)
            if m:
                return f"arrange:{m[1]}:{m[2]}"
    if t.startswith(("when playing with the top card of your library revealed", "while playing with the top card of your library revealed")) and "draw" in t:
        return "public"
    if n in {"Lens of Clarity","Glowcap Lantern"} and "look at the top card of your library" in t:
        return "private"
