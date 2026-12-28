"""Named reveal-until and replacement rulings from the frozen snapshot."""

CASES = {
    'Amplifire': {2044: 'amplify', 2045: 'amplify', 2046: 'amplify'},
    'Atla Palani, Nest Tender': {4142: 'empty'},
    'Bag of Tricks': {4880: 'empty', 4881: 'empty'},
    'Blessed Reincarnation': {6805: 'morph'},
    'Clifftop Lookout': {11809: 'empty'},
    'Collision of Realms': {12333: 'collision', 12334: 'collision'},
    'Consuming Aberration': {13031: 'empty'},
    'Demonic Consultation': {16475: 'named', 16477: 'named', 16478: 'named'},
    'Destroy the Evidence': {16775: 'empty'},
    'Divergent Transformations': {17534: 'divergent', 17537: 'divergent', 17538: 'divergent', 17539: 'divergent', 17540: 'divergent', 17541: 'divergent'},
    'Divining Witch': {17643: 'named'},
    'Erratic Explosion': {21249: 'empty'},
    'Esika, God of the Tree // The Prismatic Bridge': {21328: 'empty'},
    'Evolutionary Leap': {21793: 'empty'},
    'Gamekeeper': {25785: 'keeper'},
    'Goblin Machinist': {27672: 'empty'},
    'Hermit Druid': {30719: 'empty'},
    'Jalira, Master Polymorphist': {34974: 'empty'},
    'Kaboom!': {35723: 'empty'},
    'Madcap Experiment': {40139: 'madcap', 40140: 'madcap', 40142: 'madcap'},
    'Mass Polymorph': {41163: 'mass', 41164: 'mass', 41165: 'mass', 41166: 'mass'},
    'Mind Grind': {42228: 'empty'},
    'Polymorph': {49602: 'morph', 49603: 'morph', 49605: 'morph', 49606: 'morph'},
    'Primeval Spawn': {50138: 'spawn', 50140: 'spawn', 50141: 'spawn', 50142: 'spawn', 50143: 'spawn', 50147: 'spawn'},
    'Reality Scramble': {52394: 'scramble', 52396: 'scramble', 52398: 'scramble'},
    'Reweave': {53760: 'scramble', 53761: 'morph', 53762: 'scramble'},
    'Shape Anew': {58184: 'morph', 58186: 'morph', 58187: 'morph'},
    'Shifting Shadow': {58529: 'shadow', 58530: 'shadow', 58531: 'shadow', 58532: 'shadow'},
    'Spellshift': {61417: 'shift', 61418: 'shift', 61419: 'shift'},
    'Spoils of the Vault': {61967: 'named'},
    'Synthetic Destiny': {64900: 'mass', 64901: 'mass', 64902: 'mass', 64904: 'mass', 64905: 'mass'},
    'Telemin Performance': {65720: 'empty'},
    'Transmogrify': {69461: 'morph'},
    'Treasure Keeper': {69647: 'empty'},
    'Tunnel Vision': {70082: 'named'},
}


def select(row, card):
    return CASES.get(row["card"], {}).get(row["id"])
