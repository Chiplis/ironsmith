"""Turn history and step-specific checks."""

_CASES = {
    38487: ("Leovold, Emissary of Trest", "draw_history"),
    44556: ("Narset, Parter of Veils", "draw_history"),
    61783: ("Spirit of the Labyrinth", "draw_history"),
    69711: ("Trench Stalker", "draw_history"),
    50378: ("Proft's Eidetic Memory", "draw_history"),
    43293: ("Molten Psyche", "draw_history"),
    67969: ("Thought Sponge", "sponge"),
    57626: ("Sentinel Sarah Lyons", "entry"),
    57627: ("Sentinel Sarah Lyons", "entry"),
    57628: ("Sentinel Sarah Lyons", "entry"),
    64733: ("Swordsworn Cavalier", "entry"),
    64734: ("Swordsworn Cavalier", "entry"),
    29464: ("Gyome, Master Chef", "entry"),
    5942: ("Bellowing Elk", "entry"),
    55482: ("Saddled Rimestag", "entry"),
    59025: ("Sigardian Paladin", "counters"),
    25065: ("Fraying Sanity", "grave"),
    25114: ("Fresh Meat", "grave"),
    7769: ("Bonecache Overseer", "grave"),
    61753: ("Spirit Mirror", "conditions"),
    62653: ("Stenchskipper", "conditions"),
    18501: ("Dream Thief", "casts"),
    31595: ("Hotheaded Giant", "casts"),
    60918: ("Soul Reap", "casts"),
    9382: ("Call of the Full Moon", "casts"),
    21312: ("Eshki Dragonclaw", "casts"),
    22394: ("Fae Offering", "casts"),
    76257: ("Xerex Strobe-Knight", "casts"),
    47724: ("Pain Distributor", "casts"),
    54602: ("Rodeo Pyromancers", "casts"),
    40249: ("Magebane Lizard", "casts"),
    49901: ("Predatory Advantage", "predator"),
    49902: ("Predatory Advantage", "predator"),
    66531: ("The Balrog, Durin's Bane", "history"),
    10761: ("Chandra's Incinerator", "history"),
    56430: ("Sawblade Skinripper", "history"),
    355: ("Accomplished Alchemist", "history"),
    60846: ("Sorin of House Markov // Sorin, Ravenous Neonate", "history"),
    55046: ("Rowan, Scion of War", "history"),
}


def select(row, card):
    test = _CASES.get(row["id"])
    if test and test[0] == row["card"]:
        return test[1]
