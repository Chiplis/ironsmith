"""Compost through Coralhelm Chronicler, selected by card and ruling."""

_CASES = {
    12600: ("Compost", "early"),
    12601: ("Compulsive Research", "early"),
    12647: ("Concerted Effort", "early"),
    12662: ("Conclave Evangelist", "combat"),
    12668: ("Conclave Mentor", "early"),
    12700: ("Concord with the Kami", "choices"),
    12701: ("Concord with the Kami", "choices"),
    12703: ("Concordant Crossroads", "early"),
    12705: ("Concussive Bolt", "early"),
    12748: ("Conduit of Storms // Conduit of Emrakul", "combat"),
    12750: ("Conduit of Worlds", "control"),
    12751: ("Conduit of Worlds", "control"),
    12771: ("Confiscation Coup", "early"),
    12820: ("Congregation at Dawn", "early"),
    12857: ("Conqueror's Galleon // Conqueror's Foothold", "combat"),
    12876: ("Conquest Mission", "permanent"),
    12932: ("Conspiracy Theorist", "combat"),
    12935: ("Conspiracy Unraveler", "control"),
    12937: ("Conspiracy Unraveler", "control"),
    12940: ("Constable of the Realm", "permanent"),
    12993: ("Consulate Surveillance", "choices"),
    13017: ("Consult the Star Charts", "choices"),
    13025: ("Consumed by Greed", "choices"),
    13044: ("Consuming Blob", "permanent"),
    13069: ("Consumptive Goo", "permanent"),
    13080: ("Contagion Clasp", "permanent"),
    13108: ("Containment Breach", "permanent"),
    13115: ("Containment Membrane", "aura"),
    13117: ("Containment Priest", "control"),
    13119: ("Containment Priest", "control"),
    13163: ("Contested War Zone", "war"),
    13164: ("Contested War Zone", "war"),
    13166: ("Contested War Zone", "war"),
    13176: ("Contractual Safeguard", "choices"),
    13184: ("Controlled Instincts", "aura"),
    13189: ("Convenient Target", "aura"),
    13198: ("Convert to Slime", "permanent"),
    13199: ("Convert to Slime", "permanent"),
    13203: ("Conviction", "aura"),
    13218: ("Coordinated Barrage", "combat"),
    13219: ("Coordinated Barrage", "combat"),
    13222: ("Copper Gnomes", "choices"),
    13269: ("Coral Colony", "permanent"),
    13278: ("Coralhelm Chronicler", "control"),
}


def select(row, card):
    entry = _CASES.get(row["id"])
    if entry and entry[0] == row["card"]:
        return entry[1]
