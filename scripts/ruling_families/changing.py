"""Changes to words, color, control, and exchanged life totals."""
_TEXT = {
    "Sleight of Mind": "color", "Alter Reality": "color", "Glamerdye": "color",
    "Magical Hack": "land", "Artificial Evolution": "creature",
    "Mind Bend": "both", "Whim of Volrath": "both", "Crystal Spray": "both",
    "Trait Doctoring": "both",
}
_SWAP = {"Switcheroo", "Shifting Loyalties", "Role Reversal", "Trade the Helm", "Shrewd Negotiation"}
_LIFE = {"Axis of Mortality", "Profane Transfusion", "Mirror Universe", "Magus of the Mirror",
         "Mister Negative", "Psychic Transfer", "Soul Conduit"}


def select(row, card):
    n = row["card"]
    t = row["comment"].lower().replace("’", "'")
    if t.startswith("if two or more effects attempt to modify how many counters"):
        if n in {"Caradora, Heart of Alacria", "Conclave Mentor", "High Score",
                 "Kami of Whispered Hopes", "Michelangelo, Weirdness to 11",
                 "Ozolith, the Shattered Spire", "Solid Ground", "Prairie Dog"}:
            return "order:add"
        if n in {"Dr. Joseph M'Benga", "Loading Zone", "The Earth Crystal", "Vorinclex, Monstrous Raider"}:
            return "order:double"
        if n in {"Lt. Cmdr. Geordi La Forge", "Optimization Annex"}:
            return "order:charge"
    if t.startswith("compleated is a replacement effect") and "loyalty counters" in t:
        return "loyalty"
    if t.startswith("although originally printed") and "color indicator can't be affected by text-changing" in t:
        return "indicator"
    if t.startswith("changing a permanent's color won't change its text") and n.endswith(" Wisps"):
        return "wisp"
    if n in _TEXT:
        for start, rule in [
            ("changing the text of a spell", "retarget"),
            ("if you change the text of a spell", "permanent"),
            ("can target a card with no", "blank"),
            ("it only changes what is printed", "granted"),
            ("glamerdye changes only words", "granted"),
            ("trait doctoring's effect changes only", "granted"),
            ("if a creature's creature type has been changed", "granted"),
            ("it can be used to change a land", "mana"),
            ("if the basic land type of a land", "mana"),
            ("you can't change proper nouns", "name"),
            ("you can't sleight proper nouns", "name"),
            ("you choose the words", "choose"),
            ("you choose the two color words", "choose"),
            ("you choose what word", "choose"),
            ("it can't change a word", "choose"),
            ("can't change a color word", "choose"),
            ("glamerdye's effect has no duration", "duration"),
            ("glamerdye can't affect the keyword fear", "fear"),
            ("alters all occurrences", "all"),
            ("glamerdye affects each instance", "all"),
            ("trait doctoring changes the color word", "all"),
        ]:
            if t.startswith(start):
                return f"words:{_TEXT[n]}:{rule}"
    if n == "Exchange of Words" and "text" in t:
        return "boxes"
    if n in _LIFE:
        if t.startswith(("when the life totals are exchanged", "when life totals are exchanged", "use the difference between the life totals")):
            return "life"
        if t.startswith(("if a player can't gain life", "if an effect says that a player can't lose life")):
            return "locked"
    if n in ("Tree of Redemption", "Tree of Perdition", "Evra, Halcyon Witness") and ("toughness" in t or "power-modifying" in t or "evra's power" in t or "isn't on the battlefield" in t):
        return "tree"
    if n in _SWAP:
        if t.startswith("if one of the target") and "illegal" in t:
            return "invalid"
        if t.startswith("you don't have to control either"):
            return "neither"
        if t.startswith("gaining control of an aura") or t.startswith("gaining control of an equipment"):
            return "gear"
        if t.startswith("either target can have") or t.startswith("role reversal's effect lasts"):
            return "lasting"
        if t.startswith("gaining control of an artifact or creature"):
            return "host"
    if n == "Juxtapose" and "exchange" in t:
        return "juxtapose"
    if n in ("Confiscate", "Carry Away", "Wrong Turn", "Giant's Grasp", "Vulshok Battlemaster", "Stolen Uniform") and row["id"] in (12769,9915,76147,26667,73945,62861):
        return "attached"
    if t.startswith(("other replacement effects that would change the number of loyalty counters", "the compleated ability looks only at whether")) and "compleated" in card.get("oracle_text", "").lower():
        return "loyalty"
