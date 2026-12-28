"""Exile, linked casting, face-down and snow permanent permissions."""

CASES = {
    'Bard Class': {5234: 'bard', 5235: 'bard', 5237: 'bard'},
    'Blightwing Bandit': {6895: 'theft', 6897: 'theft'},
    'Chandra, Fire Artisan': {10802: 'timed'},
    'Chandra, Torch of Defiance': {10869: 'chandra'},
    'Court of Locthwain': {13662: 'access', 13665: 'access'},
    'Dauthi Voidwalker': {15529: 'voidwalker', 15532: 'voidwalker', 15533: 'voidwalker'},
    'Draugr Necromancer': {18364: 'timed'},
    "Dream-Thief's Bandana": {18512: 'theft', 18514: 'theft'},
    'Fiend of the Shadows': {23524: 'theft'},
    'Gonti, Canny Acquisitor': {28088: 'theft', 28090: 'theft'},
    'Gonti, Lord of Luxury': {28095: 'theft', 28097: 'access', 28098: 'access'},
    'Illithid Harvester // Plant Tadpoles': {32329: 'illithid', 32330: 'illithid', 32337: 'illithid', 32338: 'illithid', 32339: 'illithid', 32340: 'illithid'},
    'Jorn, God of Winter // Kaldring, the Rimestaff': {35460: 'kaldring', 35461: 'kaldring', 35466: 'kaldring', 35468: 'kaldring', 35477: 'kaldring', 35478: 'kaldring'},
    'Lukka, Coppercoat Outcast': {39860: 'lukka', 39862: 'lukka', 39864: 'lukka', 39865: 'lukka', 39866: 'lukka', 39867: 'lukka'},
    'Nightveil Specter': {45333: 'theft', 45335: 'theft'},
    'Outpost Siege': {47454: 'outpost', 47455: 'outpost', 47456: 'outpost', 47459: 'outpost'},
    'Psychic Theft': {50715: 'timed', 50716: 'timed', 50717: 'timed'},
    'Rashmi and Ragavan': {52079: 'rashmi', 52082: 'rashmi', 52083: 'rashmi', 52084: 'rashmi', 52085: 'rashmi', 52086: 'rashmi'},
    'Rev, Tithe Extractor': {53646: 'theft', 53647: 'theft', 53648: 'theft'},
    'Rocco, Street Chef': {54545: 'timed', 54546: 'timed'},
    'Share the Spoils': {58228: 'spoils', 58229: 'spoils', 58230: 'spoils'},
    'Shared Fate': {58234: 'shared', 58235: 'shared', 58236: 'shared', 58237: 'shared', 58238: 'shared'},
    'Spelljack': {61385: 'spelljack', 61387: 'spelljack'},
    'Theater of Horrors': {67688: 'timed', 67689: 'timed'},
    'Thief of Sanity': {67788: 'theft', 67790: 'theft', 67792: 'theft'},
    'Valakut Exploration': {71940: 'timed'},
    'Visions of Phyrexia': {73375: 'timed', 73376: 'timed'},
    'Vivien, Champion of the Wilds': {73441: 'timed', 73442: 'timed', 73443: 'timed'},
    'Voltaic Visionary // Volt-Charged Berserker': {73830: 'timed', 73831: 'timed'},
}


def select(row, card):
    return CASES.get(row["card"], {}).get(row["id"])
