"""Card-specific return timings. Snapshot IDs also require a matching subject."""

_EXACT = {
    18495: ('Dream Stalker', 'self'),
    19093: ('Dust Elemental', 'self'),
    20210: ('Emancipation Angel', 'self'),
    37428: ('Kor Skyfisher', 'self'),
    58782: ('Shrieking Drake', 'self'),
    62305: ('Stampeding Serow', 'self'),
    62307: ('Stampeding Wildebeests', 'self'),
    62913: ('Stonecloaker', 'self'),
    63078: ('Stormfront Riders', 'self'),
    75057: ('Whitemane Lion', 'self'),
    13: ("Aang's Iceberg", 'exile'),
    1665: ('All-Fates Stalker', 'exile'),
    2249: ('Angel of Condemnation', 'exile'),
    2253: ('Angel of Condemnation', 'exile'),
    5108: ('Banish to Another Universe', 'exile'),
    9040: ('Buried in the Garden', 'exile'),
    9345: ("Calix, Destiny's Hand", 'exile'),
    10575: ('Chained to the Rocks', 'exile'),
    10576: ('Chained to the Rocks', 'exile'),
    10580: ('Chained to the Rocks', 'exile'),
    10615: ('Chains of Custody', 'exile'),
    12943: ('Constable of the Realm', 'exile'),
    13787: ('Crack in Time', 'exile'),
    17060: ('Dimensional Exile', 'exile'),
    19041: ('Dusk Rose Reliquary', 'exile'),
    19222: ('Earth Kingdom Jailer', 'exile'),
    22494: ('Faith Unbroken', 'exile'),
    22497: ('Faith Unbroken', 'exile'),
    27101: ('Glass Casket', 'exile'),
    29876: ('Hardlight Containment', 'exile'),
    30566: ('Henchbots', 'exile'),
    32690: ('In the Trenches', 'exile'),
    32694: ('In the Trenches', 'exile'),
    35503: ('Journey to Oblivion', 'exile'),
    38022: ('Lassoed by the Law', 'exile'),
    40555: ('Malfunctioning Holodeck', 'exile'),
    46767: ('On Thin Ice', 'exile'),
    47323: ('Ossification', 'exile'),
    50279: ('Prison Realm', 'exile'),
    58388: ('Sheltered by Ghosts', 'exile'),
    59097: ('Sigrid, God-Favored', 'exile'),
    62505: ('Static Net', 'exile'),
    62509: ('Static Net', 'exile'),
    62515: ('Static Prison', 'exile'),
    63844: ('Summon: Ixion', 'exile'),
    64438: ('Suspension Field', 'exile'),
    69529: ('Trapjaw Tyrant', 'exile'),
    70178: ('Turncoat Kunoichi', 'exile'),
    2250: ('Angel of Condemnation', 'token'),
    12945: ('Constable of the Realm', 'token'),
    59098: ('Sigrid, God-Favored', 'token'),
    8187: ('Brain Maggot', 'hand'),
    8188: ('Brain Maggot', 'hand'),
    8190: ('Brain Maggot', 'hand'),
    16126: ('Deep-Cavern Bat', 'hand'),
    37023: ('Kitesail Freebooter', 'hand'),
    19720: ('Eldrazi Displacer', 'blink_token'),
    23227: ('Felidar Guardian', 'blink_token'),
    32405: ("Illusionist's Stratagem", 'blink_token'),
    51669: ('Raise the Draugr', 'twin'),
    51670: ('Raise the Draugr', 'twin'),
    53595: ('Return from Extinction', 'twin'),
    53596: ('Return from Extinction', 'twin'),
    71051: ('Unbury', 'twin'),
    71052: ('Unbury', 'twin'),
}


def select(row, card):
    name = row["card"]
    match = _EXACT.get(row["id"])
    if match and match[0] == name:
        return match[1]
    t = row["comment"].lower().replace("’", "'")
    if t.startswith("putting the card onto the battlefield is optional. when the ability resolves"):
        return "optional"
    if t.startswith("you choose the creature to return on resolution of the triggered ability. this is not targeted"):
        return "bounce"
    if t.startswith("each trial has an ability to return to your hand when a cartouche enters"):
        return "trial"
    if name in {"Dread","Guile","Hostility","Purity","Vigor"}:
        for start, key in [("although this ability triggers when the incarnation", "grave"),
                           ("if the incarnation had lost this ability", "lost"),
                           ("if the incarnation is removed from the graveyard", "removed"),
                           ("the last ability triggers when the incarnation", "zones")]:
            if t.startswith(start):
                return key
    if name.startswith("Enduring "):
        if t.startswith("a token that's a copy of"):
            return "enduring-token"
        if t.startswith("if a nontoken permanent that's a copy of"):
            return "enduring-copy"
        if "and glimmer are both creature types" in t:
            return "enduring"
