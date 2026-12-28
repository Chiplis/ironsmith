"""Multiplayer offers and alternative payments."""
CASES = {
    8175: ('Brain Gorgers', 'counter'),
    8176: ('Brain Gorgers', 'counter'),
    8177: ('Brain Gorgers', 'counter'),
    15465: ('Dash Hopes', 'counter'),
    15466: ('Dash Hopes', 'counter'),
    15467: ('Dash Hopes', 'counter'),
    48661: ('Phantasmagorian', 'counter'),
    48662: ('Phantasmagorian', 'counter'),
    48663: ('Phantasmagorian', 'counter'),
    65854: ('Temporal Extortion', 'counter'),
    65855: ('Temporal Extortion', 'counter'),
    840: ('Aether Rift', 'offer'),
    841: ('Aether Rift', 'offer'),
    53328: ('Reservoir Kraken', 'offer'),
    59351: ('Sin Prodder', 'offer'),
    59504: ('Sivriss, Nightmare Speaker', 'offer'),
    64730: ('Sword-Point Diplomacy', 'offer'),
    64731: ('Sword-Point Diplomacy', 'offer'),
    72845: ('Vexing Devil', 'offer'),
    13613: ('Court of Ambition', 'torment'),
    45174: ('Nicol Bolas, the Deceiver', 'torment'),
    45175: ('Nicol Bolas, the Deceiver', 'torment'),
    48462: ('Perforating Artist', 'torment'),
    48466: ('Perforating Artist', 'torment'),
    49599: ('Polygraph Orb', 'torment'),
    49601: ('Polygraph Orb', 'torment'),
    50352: ('Professor Onyx', 'torment'),
    54959: ('Rottenmouth Viper', 'torment'),
    54960: ('Rottenmouth Viper', 'torment'),
    54961: ('Rottenmouth Viper', 'torment'),
    54962: ('Rottenmouth Viper', 'torment'),
    69184: ('Torment of Hailfire', 'torment'),
    69185: ('Torment of Hailfire', 'torment'),
    69187: ('Torment of Hailfire', 'torment'),
    69188: ('Torment of Hailfire', 'torment'),
    69189: ('Torment of Hailfire', 'torment'),
    69190: ('Torment of Scarabs', 'torment'),
    69191: ('Torment of Venom', 'torment'),
    69193: ('Torment of Venom', 'torment'),
    16055: ('Decoy Gambit', 'decoy'),
    16056: ('Decoy Gambit', 'decoy'),
    16057: ('Decoy Gambit', 'decoy'),
}


def select(row, card):
    item = CASES.get(row["id"])
    if item and row["card"] == item[0]:
        return item[1]

