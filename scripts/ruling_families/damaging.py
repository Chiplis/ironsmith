"""Damage, its consequences and the difference between loss and payment."""
from hashlib import sha256

# Match the complete ruling, including individual qualifications.
CASES = {
    ('Ali from Cairo', "5943cdf83b1d0bcb"): "floor",  # 1593
    ('Ali from Cairo', "72213dfe3fcb4a71"): "floor",  # 1594
    ('Angel of Grace', "a96a3b1b1042dab4"): "floor",  # 2271
    ('Angel of Grace', "5ecd0c982da37527"): "floor",  # 2274
    ("Angel's Grace", "67ab8b916cff14e0"): "floor",  # 2339
    ("Angel's Grace", "ae82a0743a998084"): "floor",  # 2343
    ('Fortune Thief', "226cc81e13712dd5"): "floor",  # 24921
    ('Fortune Thief', "a4ea099d2d355fe8"): "floor",  # 24923
    ('Fortune Thief', "6237824b994e0b16"): "floor",  # 24925
    ('Archon of Coronation', "4fe768834fa6b988"): "floor",  # 3236
    ('Eviscerator', "7f3886d3b72fe7b4"): "lose",  # 21773
    ('Subversion', "b3b8cbe0d2f4ab4a"): "lose",  # 63589
    ('Bloodthirsty Conqueror', "6dea0d7e3f9aa6b0"): "observe",  # 7350
    ('Exquisite Blood', "b5f8e98f58448123"): "observe",  # 22163
    ('Mindcrank', "b5f8e98f58448123"): "observe",  # 42285
    ('Raphael, the Muscle', "06f105ea640b6d09"): "doubled",  # 52049
    ('Sawhorn Nemesis', "20a4400146dc9aac"): "doubled",  # 56433
    ('Twinflame Tyrant', "7f20b4b5fc943603"): "doubled",  # 70322
    ('Uncivil Unrest', "5f4e985fb39651f6"): "doubled",  # 71061
    ('Blitz of the Thunder-Raptor', "bfc73fd315c8818e"): "exile",  # 6978
    ('Combustion Technique', "3e1cb386776671c5"): "exile",  # 12445
    ('Feed the Flames', "5c2c67653a35bf73"): "exile",  # 23192
    ('Fiery Annihilation', "faf45a090088514d"): "exile",  # 23561
    ('Khaaaaaaaaaaaannn!', "6618fe6210e7a5d9"): "exile",  # 36624
    ('Lava Coil', "0fb85705c6495483"): "exile",  # 38098
    ('Necrotic Wound', "c6f8ce0d7eb159ef"): "exile",  # 44788
    ('Obliterating Bolt', "ca17799bf200d3dc"): "exile",  # 46213
    ('Scorching Dragonfire', "ec0fc12e024ca771"): "exile",  # 56689
    ('Scorching Dragonfire', "239f059c2ea99375"): "exile",  # 56690 and 56691
    ('Scorchmark', "d7d3498a1a92f198"): "exile",  # 56704
    ('Aegar, the Freezing Flame', "b90c8085dcbe825e"): "excess",  # 654
    ('Aegar, the Freezing Flame', "1163604943044e36"): "excess",  # 655
    ('Aegar, the Freezing Flame', "4b4da686b12b4bfa"): "excess",  # 656
    ('Aegar, the Freezing Flame', "54dfe1a45caa9999"): "excess",  # 657
    ('Aegar, the Freezing Flame', "c65dc303f177c0e0"): "excess",  # 658
    ('Fall of Cair Andros', "118adb508460b1f9"): "excess",  # 22582
    ("Toralf, God of Fury // Toralf's Hammer", "9c6dedb090fa0173"): "excess",  # 69133
    ("Toralf, God of Fury // Toralf's Hammer", "1163604943044e36"): "excess",  # 69135
    ("Toralf, God of Fury // Toralf's Hammer", "4b4da686b12b4bfa"): "excess",  # 69136
    ("Toralf, God of Fury // Toralf's Hammer", "e446d8ed494043cd"): "excess",  # 69137
    ("Aspirant's Ascent", "1c62fe7741894c3e"): "toxic",  # 3931
    ('Basilica Shepherd', "1c62fe7741894c3e"): "toxic",  # 5416
    ('Charge of the Mites', "1c62fe7741894c3e"): "toxic",  # 10997
    ('Goliath Hatchery', "1c62fe7741894c3e"): "toxic",  # 28002
    ('Infested Fleshcutter', "1c62fe7741894c3e"): "toxic",  # 32987
    ('Mirrex', "1c62fe7741894c3e"): "toxic",  # 42515
    ('Mite Overseer', "1c62fe7741894c3e"): "toxic",  # 42961
    ('Necrogen Communion', "1c62fe7741894c3e"): "toxic",  # 44703
    ('Prosthetic Injector', "1c62fe7741894c3e"): "toxic",  # 50491
    ("Skrelv's Hive", "1c62fe7741894c3e"): "toxic",  # 59671
    ("White Sun's Twilight", "1c62fe7741894c3e"): "toxic",  # 75049
    ('Carrion Call', "98b8acbb811809ee"): "infect",  # 9901
    ('Grafted Exoskeleton', "98b8acbb811809ee"): "infect",  # 28235
    ('Tainted Strike', "98b8acbb811809ee"): "infect",  # 65099
    ('Trigon of Infestation', "98b8acbb811809ee"): "infect",  # 69797
    ('Vector Asp', "98b8acbb811809ee"): "infect",  # 72370
    ('Lancers en-Kor', "3e85d9bafc6e76e5"): "self",  # 37949
    ('Nomads en-Kor', "3e85d9bafc6e76e5"): "self",  # 45720
    ('Shaman en-Kor', "3e85d9bafc6e76e5"): "self",  # 58119
    ('Spirit en-Kor', "3e85d9bafc6e76e5"): "self",  # 61765
    ('Warrior en-Kor', "3e85d9bafc6e76e5"): "self",  # 74357
    ('Lancers en-Kor', "9bca9bbd7c611a75"): "over",  # 37950
    ('Nomads en-Kor', "73d4abb160167723"): "over",  # 45721
    ('Shaman en-Kor', "9bca9bbd7c611a75"): "over",  # 58120
    ('Spirit en-Kor', "9bca9bbd7c611a75"): "over",  # 61766
    ('Warrior en-Kor', "9bca9bbd7c611a75"): "over",  # 74358
    ('Lancers en-Kor', "c041d20234b729f0"): "repeat",  # 37952
    ('Nomads en-Kor', "c041d20234b729f0"): "repeat",  # 45723
    ('Shaman en-Kor', "c041d20234b729f0"): "repeat",  # 58122
    ('Spirit en-Kor', "c041d20234b729f0"): "repeat",  # 61768
    ('Warrior en-Kor', "c041d20234b729f0"): "repeat",  # 74360
    ('Lancers en-Kor', "28ce290cafde848a"): "combat",  # 37953
    ('Nomads en-Kor', "28ce290cafde848a"): "combat",  # 45724
    ('Shaman en-Kor', "28ce290cafde848a"): "combat",  # 58123
    ('Spirit en-Kor', "28ce290cafde848a"): "combat",  # 61769
    ('Warrior en-Kor', "28ce290cafde848a"): "combat",  # 74361
    ('Outrider en-Kor', "ba1f08b58b1174fc"): "combat",  # 47467
}


def select(row, card):
    digest = sha256(row["comment"].encode()).hexdigest()[:16]
    return CASES.get((row["card"], digest))
