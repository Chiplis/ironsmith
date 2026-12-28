"""Control changes, replacement order, token ownership, and simultaneous entry."""

# Each unique ruling is bound to both its snapshot ordinal and named subject.
GROUPS = {
    "warp": {
        "Warp World": {74309, 74310, 74311, 74312, 74313, 74314, 74315, 74316, 74317, 74318},
    },
    "gather": {
        "Gather Specimens": {26039, 26040, 26041, 26042, 26043, 26044, 26045, 26046, 26047},
    },
    "inniaz": {
        "Inniaz, the Gale Force": {33126, 33127, 33129, 33130, 33131, 33132, 33133, 33134},
    },
    "give": {
        "Donate": {17843},
        "Harmless Offering": {29899},
        "Bazaar Trader": {5682, 5683, 5684},
        "Zedruu the Greathearted": {76680, 76681, 76679},
        "Humble Defector": {31744, 31745, 31746, 31743},
    },
    "owner": {
        "Agent of Treachery": {1118},
        "Brand": {8284},
        "Coveted Falcon": {13713},
        "Despotic Scepter": {16752, 16753},
        "Enslave": {20901},
        "Homeward Path": {31324, 31325},
        "Jon Irenicus, Shattered One": {35432},
        "Misfortune's Gain": {42747},
        "Trostani Discordant": {69898},
    },
    "creator": {
        "Chatterfang, Squirrel General": {11097, 11100},
        "Divine Visitation": {17605},
        "Donatello, the Brains": {17872},
        "Draconic Visitor": {18096},
        "Holo-Engineer": {31310},
        "Peregrin Took": {48443},
        "Queen Allenal of Ruadach": {51183},
        "Quina, Qu Gourmet": {51356},
        "Stridehangar Automaton": {63315, 63311},
        "Worldwalker Helm": {75996},
    },
    "confusion": {
        "Confusion in the Ranks": {12807, 12808, 12809, 12810, 12811},
    },
    "auction": {
        "Thieves' Auction": {67797, 67798, 67799, 67800, 67801},
    },
    "swap": {
        "Daring Thief": {15313, 15321, 15317},
        "Djinn of Infinite Deceits": {17658, 17659, 17660},
        "Kitsune, Dragon's Daughter": {37074},
        "Legerdemain": {38344},
        "Oko, Thief of Crowns": {46584, 46578},
        "Puca's Mischief": {50756},
        "Role Reversal": {54717},
        "Shifting Grift": {58512, 58513, 58521, 58517},
        "Spawnbroker": {61237},
        "The Trickster-God's Heist": {67556},
        "Vedalken Plotter": {72390},
    },
    "drake": {
        "Gilded Drake": {26849, 26850},
    },
    "hold": {
        "Conquering Manticore": {12852},
        "Dragonlord Silumgar": {18224, 18222, 18223},
        "Master Thief": {41203, 41204, 41205},
        "Mind Flayer": {42226},
        "Roil Elemental": {54661, 54662, 54663},
        "Willbreaker": {75361, 75362, 75363},
    },
    "currency": {
        "Conjured Currency": {12824, 12825, 12823},
    },
    "steal": {
        "Blatant Thievery": {6720, 6721},
    },
    "order": {
        "Order of Succession": {47154, 47155, 47157},
    },
}


def select(row, card):
    for scenario, subjects in GROUPS.items():
        if row["id"] in subjects.get(row["card"], ()):
            return scenario
