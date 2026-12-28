"""Equipment effects, control and timing."""

CASES = {
    'Armory Automaton': {3537: 'automaton', 3540: 'automaton'},
    "Artificer's Hex": {3677: 'hex', 3678: 'hex'},
    'Battlefield Improvisation': {5599: 'attach_all'},
    'Bladehold War-Whip': {6649: 'deadgear'},
    'Blazing Sunsteel': {6758: 'hurt'},
    'Cloud, Ex-SOLDIER': {11960: 'attach_all'},
    'Dancing Sword': {15218: 'dies'},
    'Deathrender': {15955: 'dies'},
    'Fiendlash': {23534: 'hurt'},
    'Grip of Phyresis': {28880: 'grip'},
    'Helm of Kaldra': {30546: 'helm'},
    'Helm of the Host': {30557: 'helm'},
    'Kemba, Kha Regent': {36521: 'late'},
    'Militant Inquisitor': {42166: 'outfit'},
    'Nahiri, Forged in Fury': {44399: 'attacks', 44406: 'attacks'},
    'Ogre Geargrabber': {46449: 'grab', 46450: 'grab', 46451: 'grab', 46452: 'grab'},
    'Ogre-Head Helm': {46467: 'dies'},
    'Quest for the Holy Relic': {51255: 'lookup', 51256: 'lookup'},
    'Raksha Golden Cub': {51748: 'outfit'},
    'Reckless Crew': {52603: 'crew'},
    'Reyav, Master Smith': {53778: 'attacks'},
    'Rhuk, Hexgold Nabber': {53839: 'attacks'},
    'Scythe of the Wretched': {56991: 'scythe', 56992: 'scythe'},
    'Shagrat, Loot Bearer': {58100: 'shagrat', 58106: 'shagrat'},
    "Sorcerer's Wand": {60804: 'granted'},
    'Stoneforge Mystic': {62918: 'deadgear'},
    'Stonehewer Giant': {62920: 'lookup', 62921: 'lookup'},
    'Surestrike Trident': {64255: 'granted'},
    'Sword of the Meek': {64722: 'sword'},
    'Sylvok Lifestaff': {64824: 'dies'},
    'Thieving Skydiver': {67813: 'sky', 67815: 'sky'},
    'Toggo, Goblin Weaponsmith': {68894: 'granted'},
    'Unfinished Business': {71359: 'business'},
    'Unforge': {71363: 'unforge'},
    'Yuffie, Materia Hunter': {76563: 'yuffie', 76567: 'yuffie'},
}


def select(row, card):
    return CASES.get(row["card"], {}).get(row["id"])
