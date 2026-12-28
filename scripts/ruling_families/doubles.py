"""Additional triggers are separate choices. Copied stack abilities retain choices."""
_COPIERS = {
    'Adric, Mathematical Genius', 'Gogo, Master of Mimicry', 'Strionic Resonator',
    'The Peregrine Dynamo', 'Abstruse Archaic', "Peter Parker's Camera",
    "Tawnos, Urza's Apprentice", 'Kirol, Attentive First-Year', 'Lithoform Engine',
    'Virtue of Knowledge // Vantress Visions',
}
_TYPES = {
    "Teysa Karlov": "dies", "Drivnod, Carnage Dominus": "dies", "The Masamune": "sword",
    "Gandalf the White": "entry", "Panharmonicon": "entry", "Ancient Greenwarden": "entry",
    "Starfield Vocalist": "entry", "Traveling Chocobo": "entry", "Naban, Dean of Iteration": "entry",
    "Elesh Norn, Mother of Machines": "entry", "Yarok, the Desecrated": "entry",
    "Virtue of Knowledge // Vantress Visions": "entry",
    "Veyran, Voice of Duality": "cast", "Katara, the Fearless": "attack", "Annie Joins Up": "attack", "Chief of the Wilds": "attack",
    "Isshin, Two Heavens as One": "attack", "Wulfgar of Icewind Dale": "attack",
    "Echoes of Eternity": "attack", "Delney, Streetwise Lookout": "attack",
    "Wizard's Staff": "attack", "Splinter, Radical Rat": "attack", "Twinflame Travelers": "attack",
    "Dr. Beverly Crusher": "gain", "Krang, the All-Powerful": "draw",
    "Wayta, Trainer Prodigy": "hurt", "Felix Five-Boots": "hit",
}
_EXACT = {
    "self": [2197, 18605, 19904, 25815, 44306, 47881, 62366, 66285, 67132, 69584, 73210, 76307],
    "same": [18607, 19905, 25817, 44301, 47878, 62361, 66281, 69574, 73191, 76302],
    "outside": [19902, 47884, 76309],
    "leave": [18604, 66280, 67127],
    "generic": [2202, 44309, 18611, 66287, 67134],
    "both": [18608, 66282, 67129],
    "animated": [18610, 66284, 67131],
}


def select(row, card):
    name = card["name"]
    r = row["comment"].lower().replace("’", "'")
    if name in _COPIERS:
        if r.startswith("any choices made when"):
            return "copy:optional"
        if r.startswith("the source of the copy"):
            return "copy:source"
        if "is modal" in r:
            return "copy:mode"
        if "has an x whose value" in r:
            return "copy:x"
        if "divides damage" in r or "has damage divided" in r:
            return "copy:division"
        if ("on the stack and creates" in r or "not just one with targets" in r
                or "the copy will resolve before" in r):
            return "copy:order"
    kind = _TYPES.get(name)
    if kind:
        for mode, ids in _EXACT.items():
            if row["id"] in ids:
                return f"{kind}:{mode}"
        if "doesn't copy the triggered ability" in r:
            return kind + ":choices"
        if "trigger three times" in r and kind != "sword":
            return kind + ":many"
        if kind == "entry" and r.startswith("replacement effects are unaffected"):
            return "entry:replacement"
    return None
