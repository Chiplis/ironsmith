"""Bending, linked faces, and transformation timing."""

_CASES = {
    4475: ("Avatar Aang // Aang, Master of Elements", "aang"),
    4476: ("Avatar Aang // Aang, Master of Elements", "aang"),
    4477: ("Avatar Aang // Aang, Master of Elements", "aang"),
    4478: ("Avatar Aang // Aang, Master of Elements", "aang"),
    4480: ("Avatar Aang // Aang, Master of Elements", "aang"),
    4484: ("Avatar Aang // Aang, Master of Elements", "discount"),
    67581: ("The Unagi of Kyoshi Island", "waterbend"),
    67582: ("The Unagi of Kyoshi Island", "waterbend_limit"),
    67584: ("The Unagi of Kyoshi Island", "waterbend_limit"),
    67585: ("The Unagi of Kyoshi Island", "mana_tap"),
    67588: ("The Unagi of Kyoshi Island", "waterbend_fresh"),
    67586: ("The Unagi of Kyoshi Island", "unagi"),
    10807: ("Chandra, Fire of Kaladesh // Chandra, Roaring Flame", "chandra"),
    10815: ("Chandra, Fire of Kaladesh // Chandra, Roaring Flame", "chandra"),
    10809: ("Chandra, Fire of Kaladesh // Chandra, Roaring Flame", "emblem"),
    10812: ("Chandra, Fire of Kaladesh // Chandra, Roaring Flame", "emblem"),
    10814: ("Chandra, Fire of Kaladesh // Chandra, Roaring Flame", "emblem"),
    28918: ("Grist, Voracious Larva // Grist, the Plague Swarm", "grist"),
    28927: ("Grist, Voracious Larva // Grist, the Plague Swarm", "grist"),
    28917: ("Grist, Voracious Larva // Grist, the Plague Swarm", "insects"),
    28919: ("Grist, Voracious Larva // Grist, the Plague Swarm", "insects"),
    28926: ("Grist, Voracious Larva // Grist, the Plague Swarm", "insects"),
    18052: ("Dowsing Dagger // Lost Vale", "equipment"),
    19667: ("Elbrus, the Binding Blade // Withengar Unbound", "equipment"),
    12747: ("Conduit of Storms // Conduit of Emrakul", "combat_flip"),
    12865: ("Conqueror's Galleon // Conqueror's Foothold", "combat_flip"),
    60927: ("Soul Seizer // Ghastly Haunting", "seizer"),
    60928: ("Soul Seizer // Ghastly Haunting", "seizer"),
    59576: ("Skin Invasion // Skin Shedder", "skin"),
    45178: ("Nicol Bolas, the Ravager // Nicol Bolas, the Arisen", "bolas"),
    29439: ("Gwen Stacy // Ghost-Spider", "linked"),
    34868: ("Jacob Hauken, Inspector // Hauken's Insight", "linked"),
    34870: ("Jacob Hauken, Inspector // Hauken's Insight", "linked"),
    15310: ("Daring Sleuth // Bearer of Overwhelming Truths", "clues"),
    45564: ("Nissa, Vastwood Seer // Nissa, Sage Animist", "nissa"),
    113: ("Aberrant Researcher // Perfected Form", "study"),
    57094: ("Search for Azcanta // Azcanta, the Sunken Ruin", "study"),
    39850: ("Ludevic, Necrogenius // Olag, Ludevic's Hubris", "olag"),
    50316: ("Profane Procession // Tomb of the Dusk Rose", "procession"),
    5018: ("Ballista Watcher // Ballista Wielder", "ballista"),
    14730: ("Curse of Leeches // Leeching Lurker", "leech"),
    14739: ("Curse of Leeches // Leeching Lurker", "night"),
    64051: ("Sunder the Gateway", "incubate"),
    64097: ("Sunfall", "incubate"),
}


def select(row, card):
    test = _CASES.get(row["id"])
    if test and test[0] == row["card"]:
        return test[1]
