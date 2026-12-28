"""Elvish Hunter through Endling."""

CASES = {
    'Elvish Hunter': {20186: 'elves'},
    'Elvish Piper': {20196: 'elves'},
    'Elvish Spirit Guide': {20203: 'elves'},
    'Elvish Vatkeeper': {20205: 'elves'},
    'Elvish Warmaster': {20206: 'elves', 20207: 'elves'},
    "Embalmer's Tools": {20219: 'elves'},
    'Ember Island Production': {20227: 'ember'},
    'Embereth Skyblazer': {20253: 'ember'},
    'Embiggen': {20285: 'ember'},
    'Emerald Dragon // Dissonant Wave': {20317: 'dragon', 20319: 'dragon'},
    'Emergency Weld': {20369: 'ember'},
    'Emergent Haunting': {20372: 'ember'},
    'Emergent Sequence': {20373: 'ember', 20374: 'ember'},
    'Emergent Ultimatum': {20375: 'ultimatum', 20376: 'ultimatum'},
    'Emergent Woodwurm': {20386: 'ember'},
    'Emet-Selch of the Third Seat': {20493: 'emet'},
    'Emet-Selch, Unsundered // Hades, Sorcerer of Eld': {20498: 'emet', 20499: 'emet', 20505: 'emet', 20506: 'emet'},
    'Emissary of Grudges': {20523: 'redirect'},
    'Emissary of Soulfire': {20525: 'exalt', 20526: 'exalt'},
    'Emperor Crocodile': {20541: 'croc', 20542: 'croc'},
    'Emperor of Bones': {20550: 'eld'},
    'Empty the Laboratory': {20567: 'eld'},
    "Emrakul's Evangel": {20591: 'eld'},
    'Emrakul, the Aeons Torn': {20600: 'eld', 20602: 'eld'},
    'Emry, Lurker of the Loch': {20636: 'eld', 20640: 'eld'},
    'Encase in Ice': {20643: 'ench'},
    'Enchanted Evening': {20644: 'ench'},
    "Enchanter's Bane": {20645: 'ench'},
    'Enchantment Alteration': {20646: 'redirect'},
    'Encroaching Mycosynth': {20686: 'ench', 20687: 'ench'},
    'Encrust': {20688: 'ench', 20689: 'ench'},
    'End of the Hunt': {20692: 'end'},
    'Endless Detour': {20701: 'end', 20703: 'end'},
    'Endless Ranks of the Dead': {20725: 'end'},
    'Endless Whispers': {20729: 'end'},
    'Endling': {20732: 'end', 20737: 'end'},
}


def select(row, card):
    return CASES.get(row["card"], {}).get(row["id"])
