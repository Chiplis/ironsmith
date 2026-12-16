"""Frozen MyMTGO Ruby Storm metrics, retrieved December 14, 2026.

Keep match results separate from AI pre-sideboard game results. Observed
cast outcomes are conditional and cannot identify the effect of casting.
"""

from pauper_reference import compare_panel

SOURCE = "https://mymtgo.com/metagame/pauper/ruby-storm"
REQUIRED = [
    "Seize the Storm",
    "Seething Song",
    "Manamorphose",
    "First Day of Class",
    "Glimpse the Impossible",
]
PILOTS = {"RG Ruby Storm", "Gruul Storm", "Gruul Ruby Storm", "Ruby Storm"}
MATCHES = {
    "Dimir Control": (
        ["Murmuring Mystic", "Counterspell", "Baleful Strix"],
        "Dimir Control",
        39,
        44,
    ),
    "Jund Wildfire": (
        ["Cleansing Wildfire", "Writhing Chrysalis"],
        "Jund Midrange",
        6,
        4,
    ),
    "Mono Red Madness": (["Fiery Temper", "Sneaky Snacker"], "Red Madness", 111, 72),
    "Tron": (["Urza's Mine", "Urza's Power Plant", "Urza's Tower"], "Tron", 24, 16),
    "Grixis Affinity": (
        ["Myr Enforcer", "Ichor Wellspring"],
        "Grixis Affinity",
        25,
        31,
    ),
    "Dimir Faeries": (
        ["Spellstutter Sprite", "Moon-Circuit Hacker"],
        "Dimir Faeries",
        47,
        58,
    ),
}
CARDS = {
    "ruby_morph": ("Manamorphose", 559, 70.7),
    "ruby_goblin": ("Goblin Anarchomancer", 555, 73.3),
    "ruby_familiar": ("Thornscape Familiar", 544, 73.2),
    "ruby_song": ("Seething Song", 530, 75.7),
    "ruby_ritual": ("Desperate Ritual", 504, 73.6),
    "ruby_glimpse": ("Glimpse the Impossible", 503, 76.1),
    "ruby_impulse": ("Reckless Impulse", 492, 72.6),
    "ruby_resolve": ("Wrenn's Resolve", 467, 74.1),
    "ruby_class": ("First Day of Class", 435, 79.1),
    "ruby_cross": ("Crossover Collaboration", 424, 76.2),
    "ruby_seize": ("Seize the Storm", 401, 84.5),
}


def compare(data, rows, first):
    return compare_panel(
        data,
        rows,
        first,
        pilot_names=PILOTS,
        required=REQUIRED,
        source=SOURCE,
        kept=1128,
        games=1644,
        matches=MATCHES,
        cards=CARDS,
    )
