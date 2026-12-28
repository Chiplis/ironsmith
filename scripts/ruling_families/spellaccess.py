"""Casting permissions, additional payments and alternative prices."""
import re

_GRAVE = {"Arcade Gannon", "Danitha, New Benalia's Light", "Gisa and Geralf",
          "Karador, Ghost Chieftain", "Kess, Dissident Mage", "Lurrus of the Dream-Den",
          "Muldrotha, the Gravetide", "Raul, Trouble Shooter"}
_EXILE = {"Bell Borca, Spectral Sergeant", "Grotag Night-Runner", "Laelia, the Blade Reforged",
          "Rona, Disciple of Gix", "Valakut Exploration", "Emry, Lurker of the Loch",
          "Magmatic Channeler", "Chandra, Heart of Fire", "Locke, Treasure Hunter"}


# The baseline grants family already covers hundreds of variants. Keep
# the supplemental shared probes limited to reviewed omitted wordings.
_SUPPLEMENT = {
    846, 2934, 2999, 8195, 8365, 8370, 8663, 10107, 11840, 12055, 13544, 15671, 16660,
    17042, 18480, 19950, 21677, 25771, 26986, 27050, 27607, 27999, 32647, 32659, 34745,
    34773, 35105, 36225, 36674, 37260, 37467, 40518, 40754, 42280, 43466, 44000, 44403,
    44543, 44551, 46860, 47007, 47034, 49375, 49738, 49975, 52928, 61095, 61290, 61329,
    61429, 62834, 63156, 63981, 64282, 64349, 64481, 65180, 68063, 68479, 68480, 69446,
    69447, 71326, 72484, 75593, 76406, 76584, 76603,
}


def select(row, card):
    n, i = row["card"], row["id"]
    t = row["comment"].lower().translate(str.maketrans("’“”", "'\"\""))
    text = card.get("oracle_text", "").lower()
    if n == "Codie, Vociferous Codex":
        return {12145: "codie", 12149: "miss", 12150: "countered", 12152: "value"}.get(i)
    if n == "Ertai's Meddling":
        return {21260: "nonzero", 21262: "copy", 21264: "again", 21265: "delay", 21267: "uncast"}.get(i)
    if n == "Mind Grind" and "can't be 0" in t:
        return "nonzero"
    if n == "Falkenrath Gorger":
        return {22558: "self", 22559: "leave", 22561: "watch", 22562: "stack",
                22563: "mill", 22564: "timing", 22565: "decline",
                22566: "outlet", 22567: "discard"}.get(i)
    if n in {"Corpse Lunge", "Headless Skaab", "Makeshift Mauler", "Relentless Skaabs",
             "Stitched Drake", "Weigh Down"} and t.startswith(("you must exile exactly one creature card", "players can only respond once this spell")):
        return "skaab"
    if n in {"Allosaurus Rider", "Commandeer", "Fury of the Horde", "Soul Spike", "Sunscour"} and "exile a card from your hand to pay for itself" in t:
        return "pitch"
    if n in _GRAVE:
        if "during your main phase and the stack is empty" in t and "graveyard" in t and "companion" not in t:
            return "priority"
        if "and then have a new" in t and "same turn" in t:
            return "renew"
        if "losing control" in t and "begin to cast" in t:
            return "lose"
        if "using another permission" in t or t.startswith("if multiple effects allow"):
            return "other"
        if n.startswith("Lurrus") and "doesn't let you play lands" in t:
            return "land"
    if n in _EXILE | _GRAVE and t.startswith(("you must pay the costs to cast", "you'll still pay all costs")) and "alternative cost" in t:
        return "access"
    if n == "Rona, Disciple of Gix":
        return {54770: "priority", 54771: "unlink", 54772: "lose", 54773: "top", 54774: "face"}.get(i)
    if n in {"Backdraft Hellkite", "Dralnu, Lich Lord", "Flashback", "Katilda and Lier",
             "Lier, Disciple of the Drowned", "Past in Flames", "Return the Past",
             "Slickshot Lockpicker", "Snapcaster Mage"} and t.startswith("if you cast an instant or sorcery with {x}") and "you still choose" in t:
        return "flash"
    if n in {"Iron Verdict", "Jarl of the Forsaken", "Karfell Harbinger", "Niko Defies Destiny", "Saw It Coming"} and t.startswith("if you're casting a foretold card"):
        cost = re.search(r"foretell ((?:\{[^}]+\})+)", text)
        if cost:
            return "foretell:price:" + cost[1].upper()
    if n == "Multiple Choice" and "must choose 0" in t:
        return "named-x"
    if i == 46861 and n == "One with the Multiverse":
        return "top-paid"
    if i not in _SUPPLEMENT:
        return None
    # Only the common casting instruction is exercised, not individual enablers.
    if ("must choose 0" in t and "mana cost" in t and ("{x}" in t or " x " in t)
            and ("without paying" in text or "without paying" in t)
            and not any(w in t for w in ("mana value", "inherit", "flashback", "rather than", "another cost", "copy", "copies"))):
        return "shared:x"
    if ("mandatory additional cost" in t and "alternative cost" in t and "kicker" in t
            and ("without paying" in t or "without paying" in text)
            and not any(w in t for w in ("morph", "copy", "copies", "face down", "foretell"))):
        return "shared:prices"
