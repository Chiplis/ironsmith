"""MyMTGO Pauper snapshots, retrieved 14 December 2026.

These are human match records and cast-conditioned results. Ninjutsu
activations are separate from casting a Ninja. Missing records stay null.
"""

from pauper_reference import compare_panel

REQUIRED = [
    "Spellstutter Sprite",
    "Moon-Circuit Hacker",
    "Ninja of the Deep Hours",
    "Faerie Seer",
]
DIMIR = {"Dimir Faeries", "Dimir Control", "Ub Faeries"}
BLUE = {"Mono Blue Aggro", "Mono U Faeries", "Mono-blue Faeries", "Mono Blue Faeries"}
# Source labels, human wins and losses for Dimir and Mono-Blue respectively.
MATCHES = {
    "Dimir Control": (
        ["Murmuring Mystic", "Counterspell", "Baleful Strix"],
        "Dimir Control",
        (55, 59),
        (4, 15),
    ),
    "Jund Wildfire": (
        ["Cleansing Wildfire", "Writhing Chrysalis"],
        "Jund Midrange",
        (23, 13),
        (None, None),
    ),
    "Mono Red Madness": (
        ["Fiery Temper", "Sneaky Snacker"],
        "Red Madness",
        (136, 118),
        (22, 20),
    ),
    "Ruby Storm": (
        ["Seize the Storm", "Seething Song", "Manamorphose"],
        "Ruby Storm",
        (58, 47),
        (11, 7),
    ),
    "Grixis Affinity": (
        ["Myr Enforcer", "Ichor Wellspring"],
        "Grixis Affinity",
        (29, 77),
        (None, None),
    ),
}
DIMIR_CARDS = {
    "fae_strix": ("Baleful Strix", 1132, 53.3),
    "fae_seer": ("Faerie Seer", 1121, 53.8),
    "fae_counter": ("Counterspell", 1089, 54.0),
    "fae_sprite": ("Spellstutter Sprite", 1044, 55.8),
    "fae_brain": ("Brainstorm", 1000, 50.4),
    "fae_snuff": ("Snuff Out", 823, 54.7),
    "fae_down": ("Cast Down", 779, 51.9),
    "fae_ninja": ("Ninja of the Deep Hours", 123, 24.4),
}
BLUE_CARDS = {
    "fae_seer": ("Faerie Seer", 277, 54.5),
    "fae_sprite": ("Spellstutter Sprite", 216, 63.0),
    "fae_counter": ("Counterspell", 187, 58.3),
    "fae_miscreant": ("Faerie Miscreant", 186, 57.0),
    "fae_hacker": ("Moon-Circuit Hacker", 42, 35.7),
    "fae_ninja": ("Ninja of the Deep Hours", 32, 43.8),
}


def compare(data, rows, first, *, blue=False):
    kind, kept, games = ("mono-blue", 296, 418) if blue else ("dimir", 815, 1109)
    result = compare_panel(
        data,
        rows,
        first,
        pilot_names=BLUE if blue else DIMIR,
        required=REQUIRED
        + (["Faerie Miscreant", "Of One Mind"] if blue else ["Swamp", "Snuff Out"]),
        source=f"https://mymtgo.com/metagame/pauper/{kind}-faeries",
        kept=kept,
        games=games,
        matches={
            key: (signature, label, *(u if blue else ub))
            for key, (signature, label, ub, u) in MATCHES.items()
        },
        cards=BLUE_CARDS if blue else DIMIR_CARDS,
    )

    # MyMTGO includes land counts for only a subset of kept sevens.
    # Preserve that denominator independently of the mulligan records.
    result["human_land_sample"] = (
        dict(kept_sevens=296, reported={1: 72, 2: 119, 3: 86})
        if blue
        else dict(kept_sevens=803, reported={1: 139, 2: 348, 3: 219, 4: 86})
    )
    return result
