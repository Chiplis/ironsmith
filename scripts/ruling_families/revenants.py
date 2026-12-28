"""Named death, graveyard, token-copy and encore rulings."""

CASES = {
    'Abyssal Harvester': {274: 'harvester', 275: 'harvester', 276: 'harvester', 277: 'harvester'},
    'Anikthea, Hand of Erebos': {2445: 'harvester', 2446: 'harvester', 2448: 'harvester'},
    'Araumi of the Dead Tide': {2841: 'encore', 2842: 'encore', 2843: 'encore', 2844: 'encore', 2845: 'encore', 2846: 'encore'},
    'Arcane Artisan': {2927: 'arcane', 2929: 'arcane', 2930: 'arcane', 2931: 'arcane'},
    'Brenard, Ginger Sculptor': {8476: 'spirit', 8478: 'spirit'},
    'Cackling Counterpart': {9226: 'copies'},
    'Cadric, Soul Kindler': {9259: 'cadric', 9260: 'cadric', 9261: 'cadric', 9262: 'cadric'},
    'Cemetery Puca': {10476: 'grave', 10478: 'grave'},
    'Cleaver Skaab': {11733: 'grave', 11734: 'grave'},
    'Clone Legion': {11941: 'copies'},
    'Cursecloth Wrappings': {14814: 'harvester', 14815: 'harvester', 14816: 'harvester'},
    'Dance of Many': {15172: 'dance', 15173: 'dance', 15174: 'dance', 15175: 'dance', 15176: 'dance', 15177: 'dance'},
    'Dimir Doppelganger': {17083: 'grave'},
    'Dino DNA': {17107: 'harvester'},
    'Dollhouse of Horrors': {17762: 'grave', 17763: 'grave'},
    'Faerie Artisans': {22413: 'faerie', 22415: 'faerie', 22416: 'faerie', 22417: 'faerie', 22419: 'faerie'},
    'Fated Infatuation': {22909: 'copies'},
    'Fractured Identity': {25015: 'copies', 25016: 'copies', 25017: 'copies'},
    "Ghouls' Night Out": {26570: 'ghouls', 26571: 'ghouls', 26572: 'ghouls', 26573: 'ghouls', 26575: 'ghouls'},
    "Graywater's Fixer": {28525: 'encore', 28530: 'encore', 28531: 'encore', 28533: 'encore'},
    'Hofri Ghostforge': {31242: 'spirit', 31243: 'spirit', 31244: 'spirit', 31245: 'spirit', 31246: 'spirit', 31247: 'spirit'},
    'Phyrexian Triniform': {48961: 'encore', 48963: 'encore', 48964: 'encore', 48965: 'encore'},
    'Supplant Form': {64215: 'copies'},
    'Twinflame': {70313: 'copies'},
    'Vaultborn Tyrant': {72349: 'tyrant', 72351: 'tyrant', 72352: 'tyrant', 72353: 'tyrant'},
    'Wire Surgeons': {75569: 'encore', 75572: 'encore', 75573: 'encore', 75574: 'encore'},
}


def select(row, card):
    return CASES.get(row["card"], {}).get(row["id"])
