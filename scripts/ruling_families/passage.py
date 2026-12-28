"""Search instructions, restrictions, costs, and hidden choices."""
import re

_DESTROY = {
    "Assassin's Trophy": [3943, 3944, 3945, 3946, 3947, 3948],
    "Demolition Field": [16417, 16418], "Dire-Strain Rampage": [17193],
    "Erode": [21221], "Field of Ruin": [23502], "Frenzied Tilling": [25110],
    "Ghost Quarter": [26495, 26496, 26497], "Magmatic Hellkite": [40320, 40321],
    "Path to Exile": [48184, 48185], "Price of Freedom": [50003],
    "Sundering Eruption // Volcanic Fissure": [64065, 64066],
    "White Orchid Phantom": [75036, 75037],
}
_FIND = {
    "Skyshroud Poacher": (59893, "elf"), "Defiant Falcon": (16224, "rebel"),
    "Defiant Vanguard": (16252, "rebel"), "Lin Sivvi, Defiant Hero": (39049, "rebel"),
    "Mountain Valley": (43756, "mountain:forest"), "Grasslands": (28348, "forest:plains"),
    "Three Visits": (68175, "forest"), "Spoils of Victory": (61965, "forest:island:mountain:swamp:plains"),
    "Hunting Cheetah": (31841, "forest"), "Primal Growth": (50091, "basic"),
    "Welkin Hawk": (74817, "hawk"), "Imperial Hellkite": (32552, "dragon"),
    "Inevitable Betrayal": (32897, "creature"), "Screaming Seahawk": (56858, "hawk"),
    "Land Tax": (37961, "basic"), "Elfhame Sanctuary": (19914, "basic"),
    "Trench Gorger": (69709, "forest"), "Grozoth": (29052, "nine"),
    "Omenpath Journey": (46689, "forest"), "Skyship Weatherlight": (59890, "creature"),
    "Pattern of Rebirth": (48243, "creature"), "Pattern Matcher": (48241, "creature"),
    "Oreskos Explorer": (47176, "plains"), "Uncage the Menagerie": (71054, "creature"),
    "Corpse Harvester": (13351, "zombie"),
}


def select(row, card):
    n, i = row["card"], row["id"]
    t = row["comment"].lower().replace("’", "'")
    if n in {"Ashiok, Dream Render", "Mindlock Orb", "Leonin Arbiter", "Shadow of Doubt"}:
        if n == "Leonin Arbiter" and i in (38445, 38447, 38450, 38451, 38452, 38453):
            return "arbiter"
        if t.startswith("effects that instruct"):
            return "look"
        if t.startswith("if an effect says"):
            return "optional" if "may search" in t else "mandatory"
        if i in (3831, 38454):
            return "scope"
    if n in {"Archivist of Oghma", "Ob Nixilis, Unshackled", "Wan Shi Tong, Librarian"}:
        if "won't trigger if you search" in t:
            return "observer"
        if "won't be put" in t and "to search" in t:
            return "after"
    if n == "Archive Trap" and i in (3183, 3184, 3187, 3188, 3189):
        return "trap"
    if n == "Panglacial Wurm" and 47869 <= i <= 47875:
        return "wurm"
    if n == "Opposition Agent" and i in (46975, 46980):
        return "agent"
    if i in _DESTROY.get(n, ()):
        return "self" if i == 26495 else "decline" if i in (3943, 3946, 48185, 50003) else "illegal" if "illegal" in t else "survives"
    if n in _FIND and i == _FIND[n][0]:
        return "find:" + _FIND[n][1]
    if t.startswith(("you can choose not to find a basic land card", "you can choose to find any card with the")):
        kinds = re.findall(r"(basic land|forest|plains|swamp|mountain|island|wizard)cycling", card.get("oracle_text", "").lower())
        if kinds:
            return "cycle:" + ":".join(dict.fromkeys(k.replace(" land", "") for k in kinds))
    if n in ("Eradicate", "Scour", "Splinter", "Sowing Salt", "Lobotomy", "Quash", "Counterbore"):
        if t.startswith(("the copies must be found", "the cards you're searching for must be found")):
            return "public"
        if n == "Counterbore" and i in (13535, 13538) or n == "Quash" and i == 51170:
            return "public"
    if n == "Gamble" and i == 25775 or n == "Demonic Bargain" and i == 16471:
        return "required"
