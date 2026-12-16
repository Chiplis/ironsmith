"""Frozen Dimir Control field comparisons. Offline analysis only.

Source retrieved December 14, 2026. The site reports adjusted matchups and
raw match counts. Keep the raw counts. The site includes sideboarded matches
and multiple variations of each deck. AI records here are unsideboarded games.
"""

from pauper_reference import compare_panel

SOURCE = "https://mymtgo.com/metagame/pauper/dimir-control"
# Local label, signature, human label, observed match wins and losses.
MATCHES = {
    "Jund Wildfire": (
        ["Cleansing Wildfire", "Writhing Chrysalis"],
        "Jund Midrange",
        15,
        11,
    ),
    "Mono Red Madness": (["Fiery Temper", "Sneaky Snacker"], "Red Madness", 115, 116),
    "Ruby Storm": (["Glimpse the Impossible", "Seize the Storm"], "Ruby Storm", 44, 39),
    "Tron": (["Urza's Mine", "Urza's Power Plant", "Urza's Tower"], "Tron", 23, 30),
    "Grixis Affinity": (
        ["Myr Enforcer", "Ichor Wellspring"],
        "Grixis Affinity",
        26,
        26,
    ),
    "Dimir Faeries": (
        ["Spellstutter Sprite", "Moon-Circuit Hacker"],
        "Dimir Faeries",
        59,
        55,
    ),
}
# Published Cast/Played column and conditional win percentages. Neither is
# a target for the policy. Drawing a card and being able to cast it both select
# for a different mix of games, so higher conditional wins need not be better.
CARDS = {
    "cast_strix": ("Baleful Strix", 834, 55.0),
    "cast_counterspell": ("Counterspell", 757, 54.0),
    "cast_plunder": ("Plunder the Trollshaws", 737, 53.7),
    "cast_preordain": ("Preordain", 709, 53.3),
    "cast_mystic": ("Murmuring Mystic", 651, 59.0),
    "cast_down": ("Cast Down", 569, 56.4),
    "cast_snuff": ("Snuff Out", 556, 56.5),
    "cast_campfire": ("Campfire", 545, 57.8),
    "cast_thorn": ("Thorn of the Black Rose", 451, 63.6),
    "cut_down": ("Cut Down", 397, 53.7),
    "cast_lorien": ("Lórien Revealed", 332, 57.5),
    "cast_pierce": ("Spell Pierce", 201, 58.2),
}


def compare(data, rows, first):
    return compare_panel(
        data,
        rows,
        first,
        pilot_names={"Dimir Control"},
        required=[
            "Baleful Strix",
            "Lórien Revealed",
            "Counterspell",
            "Murmuring Mystic",
        ],
        source=SOURCE,
        kept=1545,
        games=2016,
        matches=MATCHES,
        cards=CARDS,
    )
