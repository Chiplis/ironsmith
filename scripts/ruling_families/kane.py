"""X announcements, triggered spell copies and mana-bound delayed copies."""

CASES = {
    "Magus Lucea Kane": {
        "counter": [40346], "nonmana": [40347], "triggered": [40348], "choices": [40349],
        "token": [40350, 40359], "division": [40351], "both": [40353, 40355, 40356, 40358],
        "additional": [40354], "unused": [40360],
    },
    "Unbound Flourishing": {
        "counter": [71018], "nonmana": [71020], "triggered": [71019], "order": [71021],
        "zero": [71023], "many": [71024], "additional": [71025],
        "both": [71026, 71027, 71030], "double": [71029],
    },
    "Brass Infiniscope": {"last": [8295], "live": [8296], "multiple": [8297]},
    "Dual Strike": {"counter": [18799], "limit": [18802, 18803], "division": [18804]},
    "Double Vision": {"counter": [17980], "spell": [17981, 17985], "prior": [17984]},
    "Doublecast": {"counter": [17988], "spell": [17989, 17993], "chain": [17992]},
    "Galvanic Iteration": {"counter": [25748], "spell": [25749, 25753], "chain": [25752]},
    "Repeated Reverberation": {"counter": [53198], "chain": [53202], "spell": [53203, 53204]},
    "Swarm Intelligence": {"division": [64517], "spell": [64520], "counter": [64521]},
    "Howl of the Horde": {"spell": [31660, 31661]},
    "Teach by Example": {"spell": [65541]},
    "Bonus Round": {"counter": [7840], "spell": [7841, 7846], "opponent": [7845], "kicked": [7844]},
    "Jin-Gitaxias, Progress Tyrant": {"counter": [35321], "division": [35322], "spell": [35325], "kicked": [35326]},
    "Kalamax, the Stormsire": {"counter": [35791], "spell": [35799], "prior": [35798], "kicked": [35800]},
    "Riku of Two Reflections": {"spell": [54032, 54037], "counter": [54036], "kicked": [54039]},
    "Mirari": {"counter": [42461], "spell": [42463], "decline": [42465]},
    "Thousand-Year Storm": {"counter": [68016], "division": [68018], "history": [68021], "spell": [68022, 68024]},
    "Primal Amulet // Primal Wellspring": {"bound": [50060, 50062], "twice": [50064], "lost": [50068], "gone": [50070], "other": [50071]},
    "Pyromancer's Goggles": {"bound": [51004], "twice": [51005], "lost": [51003], "gone": [51010], "other": [51011]},
    "Battlemage's Bracers": {"ability": [5630]},
    "Illusionist's Bracers": {"ability": [32396], "stolen": [32395], "sacrifice": [32398]},
    "Kurkesh, Onakke Ancient": {"ability": [37745], "sacrifice": [37744]},
    "Rings of Brighthearth": {"ability": [54101, 54103, 54104], "sacrifice": [54100]},
    "Apocalypse Hydra": {"entry": [2670, 2671]},
    "Astral Cornucopia": {"entry": [4016]},
    "Hangarback Walker": {"entry": [29804]},
    "Chalice of the Void": {"entry": [10643], "fixed": [10646]},
    "Nissa, Steward of Elements": {"entry": [45554]},
    "Hydroid Krasis": {"krasis": [31944]},
    "Hydra Broodmaster": {"brood": [31918]},
    "Wildcall": {"entry": [75214]},
}


def select(row, card):
    for key, ids in CASES.get(row["card"], {}).items():
        if int(row["id"]) in ids:
            return key
