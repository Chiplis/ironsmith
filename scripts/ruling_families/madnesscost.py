"""Discard as a cost, a game rule, or an effect and its replacement choices."""


def select(row, card):
    n = row["card"]
    r = row["comment"].lower().replace("’", "'")
    if n in {"Emrakul, the World Anew", "Falkenrath Gorger", "Shadowgrange Archfiend",
             "Avacyn's Judgment", "Violent Eruption", "Voldaren Pariah // Abolisher of Bloodlines"}:
        for prefix, mode in (
            ("falkenrath gorger's ability only", "self"),
            ("if falkenrath gorger leaves", "leave"),
            ("if you discard a vampire creature card that already", "two"),
            ("a card with madness that's discarded", "observer"),
            ("a spell cast for its madness", "stack"),
            ("cards are discarded in a magic game only", "mill"),
            ("casting a spell with madness ignores", "timing"),
            ("if you choose not to cast a card with madness", "decline"),
            ("if you discard a card with madness to pay", "cost"),
            ("if you discard a card with madness while", "resolving"),
            ("if you discard a card with madness, you discard", "choice"),
            ("madness works independently", "causes"),
            ("to determine the total cost of a spell, start", "tax"),
        ):
            if r.startswith(prefix):
                return "mad:" + mode
    if "discard" in r and "madness" in r and n in {
        "Rest in Peace", "Leyline of the Void", "Anafenza, the Foremost", "Dryad Militant",
        "Necrodominance", "Festival of Embers", "Emet-Selch, Unsundered // Hades, Sorcerer of Eld",
    }:
        return "bypass"
    if r.startswith(("if you discard " + n.lower() + " and put it onto the battlefield", "if a spell or ability an opponent controls causes you to discard")) and n in {
        "Obstinate Baloth", "Loxodon Smiter", "Dodecapod", "Wilt-Leaf Liege"
    }:
        return "duel" if "leyline" in r else "redirect"
    if n == "Quagnoth" and "discard" in r:
        if "yixlid" in r:
            return "jailer"
        if "leaves its new zone" in r:
            return "lost"
        if "leyline" in r:
            return "exiled"
    if r.startswith("discarding as a cost to cast a spell will not trigger") and n in {"Guerrilla Tactics","Psychic Purge"}:
        return "hostile"
    if n in {"Nephalia Academy","Library of Leng"} and "discard" in r:
        if "madness" in r:
            return "academy"
        if "library" in r and ("graveyard" in r or "as a cost" in r) or r.startswith(("the ability applies any time", "the discard triggers", "when you apply nephalia academy")):
            return "top"
    if r.startswith("if you discard a card as a cost to cast a spell or activate an ability") and n in {
        "Brallin, Skyshark Rider", "Rielle, the Everwise", "Surly Badgersaur"
    }:
        return "order"
    if r.startswith("an ability that triggers whenever you discard a card doesn't give you permission") or (
        n in {"Glint-Horn Buccaneer","Bartered Cow"} and "doesn't allow you to discard" in r
    ):
        return "permission"
    if n in {"Bomat Courier","Connecting the Dots"} and "discard your hand" in r and "zero cards" in r:
        return "empty"
    if n in {"Clive, Ifrit's Dominant // Ifrit, Warden of Inferno","Byway Barterer","Balin, Loremaster","U.S.S. Enterprise-C, Time-Tossed","Narset, Jeskai Waymaster"} and r.startswith("you may choose to discard your hand even"):
        return "optional"
    for name, keyword, mode in (
        ("Stromkirk Condemned", "madness", "pump"),
        ("Anje Falkenrath", "madness", "untap"),
        ("Anje's Ravager", "madness", "ravager"),
        ("Chandra, Flamecaller", "madness", "wheel"),
        ("Jace, Vryn's Prodigy // Jace, Telepath Unbound", "madness", "transform"),
        ("Ichor Slick", "madness", "cycle"),
        ("Geier Reach Sanitarium", "madness", "both"),
        ("Tourach, Dread Cantor", "madness", "apnap"),
        ("Tourach's Canticle", "madness", "pair"),
        ("Necropotence", "madness", "necro"),
        ("Trickbind", "madness", "stifle"),
        ("Shadow of the Grave", "madness", "shadow"),
        ("Prized Amalgam", "madness", "yard"),
        ("Bygone Bishop", "madness", "value"),
        ("Grave Scrabbler", "madness", "reduced"),
        ("Duskwatch Recruiter // Krallenhorde Howler","madness", "cheaper"),
        ("Energy Field", "discarding does trigger", "field"),
        ("Brink of Madness", "upkeep step begins", "upkeep"),
    ):
        if n == name and keyword in r:
            return mode
