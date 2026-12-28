"""Behavioral checks for returning permanents to hand."""

_CASES = {
    2772: ("Arachne, Psionic Weaver", "web"),
    56504: ("Scarlet Spider, Ben Reilly", "web"),
    59158: ("Silk, Web Weaver", "web"),
    61566: ("Spider-Man India", "web"),
    61570: ("Spider-Man, Brooklyn Visionary", "web"),
    61575: ("Spider-Man, Web-Slinger", "web"),
    61583: ("Spider-Sense", "web"),
    61588: ("Spider-UK", "web"),
    61596: ("Spiders-Man, Heroic Horde", "web"),
    2143: ("Ancestral Statue", "mandatory"),
    3429: ("Arid Archway", "mandatory"),
    29312: ("Guildless Commons", "mandatory"),
    36623: ("Keymaster Rogue", "mandatory"),
    63004: ("Storm Sculptor", "mandatory"),
    21384: ("Esperzoa", "mandatory"),
    41011: ("Marsh Crocodile", "mandatory"),
    54159: ("Riptide Chimera", "mandatory"),
    54501: ("Roaring Primadox", "mandatory"),
    56435: ("Sawtooth Loon", "mandatory"),
    27266: ("Glint Hawk", "limited"),
    27267: ("Glint Hawk", "limited"),
    36636: ("Khalni Gem", "limited"),
    37555: ("Krasis Incubation", "cost"),
    40345: ("Magosi, the Waterveil", "cost"),
    41387: ("Maze's End", "cost"),
    41207: ("Master Transmuter", "cost"),
    75816: ("Wonderscape Sage", "sage"),
    75817: ("Wonderscape Sage", "sage"),
    12559: ("Compelling Deterrence", "discard"),
    12561: ("Compelling Deterrence", "discard"),
    17139: ("Dinrova Horror", "discard"),
    17140: ("Dinrova Horror", "discard"),
    65873: ("Temporal Machinations", "discard"),
    12129: ("Codex Shredder", "targets"),
    50576: ("Protomatter Powder", "targets"),
    76259: ("Xiahou Dun, the One-Eyed", "targets"),
    11415: ("Chthonian Nightmare", "targets"),
    892: ("Aether Tradewinds", "split"),
    33077: ("Ingenuity Engine", "sacrifice"),
}


def select(row, card):
    name, scenario = _CASES.get(row["id"], (None, None))
    return scenario if name == row["card"] else None
