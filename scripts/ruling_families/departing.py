"""Last known characteristics of sacrificed and departing permanents."""
from hashlib import sha256


_CASES = {
    ('Abattoir Ghoul', "1154f3753490553f"): "change",  # 74
    ('Adipose Offspring', "f5f550cebbbd4882"): "emerge",  # 545
    ('Altar of Dementia', "4512bd4e7132ce44"): "amount",  # 1832
    ('Altar of Dementia', "20b055fc8df318f6"): "amount",  # 1833
    ('Anax, Hardened in the Forge', "a7d308ff5c7f5c09"): "death",  # 2131
    ("Arguel's Blood Fast // Temple of Aclazotz", "6423ccc24fd9ca2b"): "amount",  # 3421
    ('Arnyn, Deathbloom Botanist', "18e3cd0a6be7cdc1"): "death",  # 3602
    ('Ayara, Widow of the Realm // Ayara, Furnace Queen', "df3553c7933c37c6"): "mv",  # 4671
    ('Baba Lysaga, Night Witch', "5e9bc1c8a8ae5211"): "type",  # 4796
    ('Banewasp Affliction', "7d6c39c4de350969"): "death",  # 5103
    ("Basri's Lieutenant", "7e5b8b7b1cae955a"): "death",  # 5468
    ('Blazing Bomb', "ddf0d591bd28adb1"): "self",  # 6728
    ('Blood-Chin Fanatic', "f4d9c1a82665ec15"): "amount",  # 7137
    ('Bolg of the North', "970a6d1aff1eb75e"): "etb",  # 7641
    ('Boneyard Desecrator', "dfb7c2626d5bfe89"): "type",  # 7811
    ('Bottle Golems', "d5e3c370240cd662"): "death",  # 8065
    ('Brion Stoutarm', "c4ea01f57cef4453"): "amount",  # 8679
    ('Bushmeat Poacher', "1e783619e233c1b8"): "amount",  # 9135
    ('Call for Blood', "721da183319f20bc"): "spell",  # 9368
    ('Condemn', "14c0f41a92c1866d"): "change",  # 12707
    ('Consecrate // Consume', "3f0bf81d52574c9d"): "choice",  # 12877
    ('Consecrate // Consume', "3a407f9287ab6fe0"): "choice",  # 12878
    ('Consecrate // Consume', "ea9255c96e519daf"): "choice",  # 12879
    ('Consuming Vapors', "f6dc6af75c93c850"): "choice",  # 13064
    ('Dina, Essence Brewer', "8b84b43cef260b88"): "amount",  # 17095
    ('Dina, Soul Steeper', "3e8f639164d6547a"): "amount",  # 17099
    ('Disciple of Bolas', "f27388a1ec9b4e06"): "etb",  # 17263
    ('Disciple of Freyalise // Garden of Freyalise', "8b84b43cef260b88"): "etb",  # 17285
    ('Disciple of Griselbrand', "adf072b4e193093e"): "amount",  # 17287
    ('Doomgape', "0ee90ad37935ccbf"): "step",  # 17897
    ('Dying Wish', "4ab1e6aed047c99b"): "death",  # 19161
    ('Entrapment Maneuver', "47f3154ced83d5c8"): "choice",  # 20992
    ('Evereth, Viceroy of Plunder', "2fdb432ea859bdc5"): "death",  # 21688
    ('Falkenrath Aristocrat', "3d208e8ac6495666"): "type",  # 22549
    ('Falkenrath Torturer', "9935bc36ed4f8e00"): "type",  # 22572
    ('Feed the Pack', "163067f162b4f366"): "step",  # 23193
    ('Flesh Carver', "482ef5c7492052d7"): "death",  # 24395
    ('Fling', "cd9c99d5b2a3b20f"): "spell",  # 24439
    ('Foot Chopper', "65ec5b807639860d"): "hit",  # 24660
    ('Fruit of the First Tree', "faf29deefcc3d6fa"): "death",  # 25339
    ('Greater Good', "d83302aab9026469"): "amount",  # 28634
    ('Greven, Predator Captain', "ccf188d867ca0f2b"): "attack",  # 28754
    ('Gríma Wormtongue', "d4be0a106d92d580"): "type",  # 29132
    ('Heart-Piercer Manticore', "970a6d1aff1eb75e"): "etb",  # 30221
    ('Heartfire Hero', "6775331d2a702f87"): "death",  # 30234
    ('Heartfire Immolator', "2bc7778e9a98b4cd"): "self",  # 30236
    ('Ichor Explosion', "56d1851dc9dc37f7"): "spell",  # 32154
    ('Illuminor Szeras', "cbb19c7c1afe5422"): "mv",  # 32359
    ('Imskir Iron-Eater', "235511ca77a6a4fa"): "mv",  # 32651
    ('Infested Thrinax', "7f5821d83f794b53"): "death",  # 32993
    ('Jarad, Golgari Lich Lord', "15cf6c759436c2f5"): "amount",  # 34998
    ('Jenova, Ancient Calamity', "5cfd6ea0f2e57e86"): "death",  # 35130
    ("Kazuul's Fury // Kazuul's Cliffs", "970a6d1aff1eb75e"): "spell",  # 36302
    ('Kheru Dreadmaw', "bcd7883d680adf52"): "amount",  # 36653
    ('Korozda Guildmage', "e9a6151a58a5fe92"): "amount",  # 37442
    ('Lifeblood Hydra', "3e05af61f7e8ab0a"): "death",  # 38754
    ('Luminate Primordial', "29d08c134c8d8982"): "change",  # 39922
    ('Marionette Master', "d75923c1ada4cf99"): "death",  # 40938
    ('Momentous Fall', "7c8eeba5b415f886"): "spell",  # 43338
    ('Mortarpod', "8da7964e92fcd16d"): "equipment",  # 43686
    ('Murder Investigation', "c5fe5ccdeb2d92eb"): "death",  # 43935
    ('Ooze Garden', "0687b5f9e61697f8"): "amount",  # 46897
    ('Orzhov Charm', "d6afb203d982107e"): "change",  # 47292
    ('Pyrrhic Blast', "970a6d1aff1eb75e"): "spell",  # 51037
    ('Rakdos, the Muscle', "1489e86005c664a4"): "mv",  # 51725
    ('Rhovanion Rampager', "666c1754672b2600"): "attack",  # 53814
    ('Riders of the Mark', "8da3ece843631784"): "attack",  # 53916
    ('Rootwire Amalgam', "15dc853f1fdcb1c0"): "self",  # 54869
    ('Scourge of Skola Vale', "814803eedbf7f699"): "amount",  # 56751
    ('Severed Strands', "e47ccb76b9656980"): "spell",  # 57909
    ('Shard Phoenix', "45860e25028eafdd"): "self",  # 58215
    ('Shilgengar, Sire of Famine', "efcc5b85a201fcca"): "type",  # 58565
    ('Stalactite Stalker', "ad0876faa4905c55"): "self",  # 62248
    ('Surtland Flinger', "41d08281dbf7aff9"): "attack",  # 64353
    ('Syr Ginger, the Meal Ender', "26007a6d8777cf3a"): "self",  # 64934
    ('The Gitrog, Ravenous Ride', "8b84b43cef260b88"): "hit",  # 66994
    ('Thud', "b030b6df5c015679"): "spell",  # 68333
    ('Tiger-Tribe Hunter', "3dd53d314b73b4db"): "attack",  # 68598
    ('Tip the Scales', "2d408f878f17cb19"): "choice",  # 68718
    ('Tom, Bert, and William', "d83302aab9026469"): "amount",  # 68964
    ('Tormented Thoughts', "53b84f13e67e9a36"): "spell",  # 69199
    ('Tribute to Hunger', "16f57cd03d1938e1"): "choice",  # 69760
    ('Vendetta', "0089e64156245936"): "change",  # 72511
    ('Vincent Valentine // Galian Beast', "7f8788cb114777bf"): "death",  # 73070
    ('Vish Kal, Blood Arbiter', "0f9fff58cd31af2e"): "amount",  # 73325
    ('Voldaren Thrillseeker', "cd27cce4abb620d0"): "self",  # 73769
    ('Wall of Limbs', "eb078bbb07daf20b"): "self",  # 74061
    ('Wick, the Whorled Mind', "b8e36ed4eee023ee"): "amount",  # 75066
    ('Ziatora, the Incinerator', "ef7c1c75739ae6a6"): "step",  # 76801
}


def select(row, card):
    text = " ".join(row["comment"].split())
    return _CASES.get((row["card"], sha256(text.encode()).hexdigest()[:16]))
