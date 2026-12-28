"""Prepared spells from non-prepare sources and named preparation cards."""
_SOURCES = {"Codie, Ravenous Codex":12130, "Hexhaven Dueling Arena":30833}
_RULES = ("repeat","absent","zones","cast","copy","free","exceptions",None,
          "abilities","change","unprepare","name","control","base","sba")
_NAMED = {
    "Biblioplex Tomekeeper": {6223:"modes"},
    "Skycoach Waypoint": {59840:"repeat"},
    "Dirgur Focusmage": {17223:"discount",17228:"order"},
    "Eccentric Pestfinder": {19373:"life"},
    "Eiganjo Dynastorian": {19607:"attackers"},
    "Emeritus of Abundance": {20418:"lands"},
    "Emeritus of Conflict": {20434:"third",20443:"again"},
    "Emeritus of Woe": {20482:"dead"},
    "Ennis, Debate Moderator": {20870:"exile"},
    "Grave Researcher": {28401:"x",28407:"trigger",28411:"clone",28413:"emperor"},
    "Harmonized Trio": {29932:"helpers"},
    "Heartwood Crafter": {30309:"heartwood"},
    "Joined Researchers": {35398:"more"},
    "Konstrari Improviser": {37386:"heartwood"},
    "Lorehold Archivist": {39618:"token",39625:"grave",39628:"printed"},
    "Naktamun Lorespinner": {44441:"hand"},
    "Pigment Wrangler": {49051:"palette"},
    "Woodwork Prodigy": {75890:"heartwood"},
}
def select(row,card):
    n=row["card"]
    idx=int(row["id"])
    if n in _SOURCES:
        offset=idx-_SOURCES[n]
        if 0<=offset<len(_RULES):
            return _RULES[offset]
    return _NAMED.get(n.split(" // ")[0],{}).get(idx)
