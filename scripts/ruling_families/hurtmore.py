"""Life changes during resolution and through damage interactions."""
from hashlib import sha256

CASES = {
    ('Arni Slays the Troll', "05c905c26c74063e"): "amount",  # 3582
    ('Aven Gagglemaster', "fe661740e3dc77b6"): "amount",  # 4531
    ('Bighorner Rancher', "fc4a2ec9c4e47051"): "amount",  # 6262
    ('Huatli, Warrior Poet', "67b58781b2a92fdc"): "amount",  # 31708
    ('Huatli, Warrior Poet', "61fffd90fc2297d9"): "amount",  # 31709
    ('Honorable Scout', "efa938e21060e742"): "amount",  # 31366
    ('Kithkin Zealot', "d568b849c15780b2"): "amount",  # 37046
    ("Predator's Rapport", "da352a0fef0b6c5e"): "amount",  # 49898
    ('Mine Worker', "b77ab7db8039f010"): "amount",  # 42378
    ('Ajani, Caller of the Pride', "7f15f792121715f4"): "amount",  # 1325
    ('Basilica Bell-Haunt', "cceef5a895ae701d"): "discard",  # 5406
    ('Diplomacy of the Wastes', "16e2708895e2f1c4"): "discard",  # 17157
    ("Kroxa, Titan of Death's Hunger", "0ec2c36e334627de"): "discard",  # 37645
    ('Witness the End', "786b205d6ac10598"): "discard",  # 75707
    ("Undercity's Embrace", "a918e44d66597b8d"): "discard",  # 71152
    ("Undercity's Embrace", "b2acb0a93d00ebe9"): "discard",  # 71153
    ('Bitterblossom', "a9d2a828a54b7ca4"): "life",  # 6510
    ('Blessed Sanctuary', "886002fed8901416"): "life",  # 6813
    ('Blood Host', "5ba00177ccb1078e"): "life",  # 7066
    ('Form of the Dinosaur', "5fe56ef018aceffb"): "life",  # 24837
    ('Fretwork Colony', "d19300896d203b6b"): "life",  # 25116
    ('Healing Grace', "b3ca94017110edaa"): "life",  # 30187
    ('Markov Purifier', "038d2636e0e69d67"): "life",  # 40993
    ('Savage Gorger', "96a3f739fefea220"): "life",  # 56341
    ('Vampire Lacerator', "c15d8da918517a43"): "life",  # 72074
    ('Xantcha, Sleeper Agent', "f68fc5cc5e00a246"): "life",  # 76212
    ('Brightflame', "f1045b6ff2274569"): "deal",  # 8575
    ('Consume Spirit', "1056da2d22380d96"): "deal",  # 13020
    ('Corrupt', "7368aec78c241f55"): "deal",  # 13396
    ('Corrupt', "5cf4a0b847f6d5aa"): "deal",  # 13397
    ('Drain Life', "23529c27362c39ec"): "deal",  # 18278
    ('Firemane Avenger', "9cb78cbd14451a53"): "deal",  # 23952
    ('Last Kiss', "cb836584cd99906f"): "deal",  # 38025
    ('Inspired Ultimatum', "82ef7ee2686999c5"): "deal",  # 33330
    ('Crumble', "de912160cc2a010b"): "targets",  # 14239
    ('Divine Offering', "c66da36476397f9a"): "targets",  # 17577
    ("Erebos's Intervention", "516ed1edf8743f93"): "targets",  # 21151
    ('Grave Robbers', "e4913a2d31b90f9c"): "targets",  # 28414
    ('Shadowfeed', "1244db7aac948045"): "targets",  # 58045
    ('Traveling Minister', "8dd7187f00c9e277"): "targets",  # 69587
    ('Enter the God-Eternals', "e0b90ccbebfaf595"): "targets",  # 20922
    ('Enter the God-Eternals', "2ddb524c819f9379"): "targets",  # 20923
    ('Turn the Earth', "b96310c653513c4c"): "targets",  # 70155
    ('Take Heart', "f60a305be4e0e7af"): "targets",  # 65141
    ('Death Begets Life', "20b61c2b4d331230"): "destroy",  # 15846
    ('Death Begets Life', "8ab1893e80e2172e"): "destroy",  # 15847
    ('Fumigate', "b8d4fca70843b835"): "destroy",  # 25389
    ('Fumigate', "8ecf66ab36303140"): "destroy",  # 25390
    ("Kaya's Wrath", "d4c598455527373b"): "destroy",  # 36243
    ('Noxious Gearhulk', "be792abd11de81a7"): "destroy",  # 45854
    ('Ori, Plate Stacker', "a0736571554d5978"): "destroy",  # 47190
    ('Ori, Plate Stacker', "32687501f094d449"): "destroy",  # 47191
    ('Orzhov Charm', "42ceb23563913672"): "destroy",  # 47294
    ('Surge of Righteousness', "921c30fa1becb93b"): "destroy",  # 64276
    ('Breathe Your Last', "6fe384284aaf350f"): "destroy",  # 8441
    ("Misfortune's Gain", "46d73f0321e84602"): "origin",  # 42746
    ('Oust', "86ec7ed36d3a14ce"): "origin",  # 47380
    ('Path of Peace', "f346bbe7d1aca26e"): "origin",  # 48177
    ('Lifelink', "7e133259a2c66a7e"): "origin",  # 38775
    ('Spiteful Shadows', "4098a34d7a51f15e"): "origin",  # 61843
    ('Vito, Thorn of the Dusk Rose', "226826fc89f2653c"): "origin",  # 73408
    ('Wrack with Madness', "9a6e7231f350d004"): "origin",  # 76043
    ('Essence Sliver', "e7aee0115fc27c97"): "strike",  # 21415
    ('Exalted Angel', "e7aee0115fc27c97"): "strike",  # 21814
    ('Wall of Essence', "d825411de1fdbb00"): "strike",  # 74054
    ('Sunbond', "b7afaaa7421cdd64"): "strike",  # 64039
    ('Trelasarra, Moon Dancer', "a83899237777a091"): "strike",  # 69700
    ('Souls of the Faultless', "ea04ca8b7e8985c0"): "strike",  # 61074
    ('Quietus Spike', "1ffbe902b7db6a6c"): "strike",  # 51328
    ('Raving Dead', "e2e6d1689cf5616a"): "strike",  # 52269
    ('Scytheclaw', "a49f0b7e4beb9a10"): "strike",  # 56997
    ('Sylvok Lifestaff', "12e962a1555ae19f"): "moving",  # 64824
    ('Viridian Harvest', "8c3318f934df5e9b"): "moving",  # 73169
    ('Piru, the Volatile', "ba1b03cef27fc46b"): "moving",  # 49200
    ('Regal Caracal', "4d9bf051a8fadd03"): "moving",  # 52862
    ('Thraben Doomsayer', "efa61bde932b1fa2"): "moving",  # 68026
    ('Thraben Doomsayer', "481b53126a2f2171"): "moving",  # 68027
    ('Lagonna-Band Elder', "af4025a7c3590435"): "moving",  # 37893
    ('Parasitic Strix', "7079c551b7a87975"): "moving",  # 48010
}


def select(row, card):
    digest = sha256(row["comment"].encode()).hexdigest()[:16]
    return CASES.get((row["card"], digest))
