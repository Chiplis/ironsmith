"""Pauper Red Madness snapshot retrieved December 14, 2026.

These are field-wide human results for offline comparisons. The match
records have a different denominator from pre-sideboard AI games. Casting
a particular card is correlated with game state and deck construction.
"""

from pauper_reference import compare_panel

SOURCE = "https://mymtgo.com/metagame/pauper/red-madness"
REQUIRED = [
    "Fiery Temper",
    "Lightning Bolt",
    "Faithless Looting",
    "Sneaky Snacker",
    "Fireblast",
    "Guttersnipe",
    "Lava Dart",
]
PILOTS = {
    "Red Deck Wins",
    "Mono Red Madness",
    "Madness Burn",
    "Burn",
    "Red Madness",
    "Monored Madness",
    "Radness",
}
MATCHES = {
    "Dimir Control": (
        ["Murmuring Mystic", "Counterspell", "Baleful Strix"],
        "Dimir Control",
        116,
        115,
    ),
    "Jund Wildfire": (
        ["Cleansing Wildfire", "Writhing Chrysalis"],
        "Jund Midrange",
        27,
        18,
    ),
    "Ruby Storm": (
        ["Seize the Storm", "Seething Song", "Manamorphose"],
        "Ruby Storm",
        72,
        111,
    ),
    "Tron": (["Urza's Mine", "Urza's Power Plant", "Urza's Tower"], "Tron", 43, 47),
    "Grixis Affinity": (
        ["Myr Enforcer", "Ichor Wellspring"],
        "Grixis Affinity",
        57,
        67,
    ),
    "Dimir Faeries": (
        ["Spellstutter Sprite", "Moon-Circuit Hacker"],
        "Dimir Faeries",
        118,
        136,
    ),
}
CARDS = {
    "burn_grab": ("Grab the Prize", 2286, 57.0),
    "burn_temper": ("Fiery Temper", 2283, 56.4),
    "burn_rob": ("Highway Robbery", 2207, 55.0),
    "burn_bolt": ("Lightning Bolt", 2024, 60.2),
    "burn_snipe": ("Guttersnipe", 1940, 60.0),
    "burn_dart": ("Lava Dart", 1852, 60.9),
    "burn_loot": ("Faithless Looting", 1686, 53.7),
    "burn_kessig": ("Kessig Flamebreather", 1613, 52.0),
    "burn_epic": ("Voldaren Epicure", 1443, 56.1),
    "burn_fire": ("Fireblast", 1252, 80.1),
}


def compare(data, rows, first):
    for d in data["decks"]:
        if d["style"] == "aggro" and d["main"].get("Mountain", 0) < 16:
            raise ValueError("expected red main deck")
    return compare_panel(
        data,
        rows,
        first,
        pilot_names=PILOTS,
        required=REQUIRED,
        source=SOURCE,
        kept=2537,
        games=3369,
        matches=MATCHES,
        cards=CARDS,
    )
