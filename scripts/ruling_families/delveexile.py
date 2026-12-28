"""Exile, copy, and graveyard cost interactions."""

CASES = {
    'Body Double': {7509: 'mime', 7510: 'mime'},
    'Cemetery Gatekeeper': {10470: 'cemetery'},
    'Cemetery Illuminator': {10471: 'cemetery'},
    'Cemetery Protector': {10473: 'cemetery'},
    'Cemetery Prowler': {10474: 'cemetery', 10475: 'cemetery'},
    'Curie, Emergent Intelligence': {14630: 'curie', 14631: 'curie', 14633: 'curie', 14635: 'curie'},
    'Dermotaxi': {16637: 'taxi', 16638: 'taxi'},
    "Drach'Nyen": {18076: 'imprint', 18077: 'imprint', 18078: 'imprint'},
    'Embodiment of Agonies': {20293: 'agony', 20295: 'agony', 20296: 'agony', 20297: 'agony', 20298: 'agony'},
    'Lazav, Familiar Stranger': {38173: 'lazav', 38176: 'lazav', 38178: 'lazav'},
    'Misthollow Griffin': {42906: 'griffin', 42907: 'griffin', 42908: 'griffin', 42909: 'griffin'},
    'Phyrexian Devourer': {48858: 'devour'},
    'Phyrexian Grimoire': {48902: 'grimoire', 48903: 'grimoire'},
    'Phyrexian Ingester': {48908: 'imprint', 48909: 'imprint', 48910: 'imprint'},
    'Pull from Eternity': {50766: 'faceup'},
    'Riftsweeper': {53986: 'faceup'},
    'Serpentine Curve': {57771: 'counters', 57772: 'counters'},
    'Slime Against Humanity': {60073: 'counters', 60074: 'counters'},
    'Soulflayer': {61057: 'delve'},
    'Storm Elemental': {62966: 'storm', 62967: 'storm'},
    'The Capitoline Triad': {66617: 'triad', 66621: 'locked', 66623: 'triad', 66624: 'triad', 66625: 'triad'},
    "The Kenriths' Royal Funeral": {67052: 'funeral', 67053: 'funeral'},
    'The Mimeoplasm': {67213: 'mime', 67214: 'mime', 67215: 'mime', 67216: 'mime', 67217: 'mime'},
}


def select(row, card):
    return CASES.get(row["card"], {}).get(row["id"])
