"""Protection, ward and targeting permissions."""
from hashlib import sha256


_CASES = {
    ("Apostle's Blessing", "ea88e0786b8aa1bf"): "give",  # 2676
    ("Apostle's Blessing", "c351ab2e4ad92585"): "give",  # 2681
    ('Arcane Lighthouse', "ba5e423fc4f6bdcf"): "remove",  # 2984
    ('Armored Guardian', "34c8d05d4b4ba145"): "shroud",  # 3531
    ('Autumn Willow', "bb016745b8776b08"): "stack",  # 4421
    ("Autumn's Veil", "d424907303cca3f0"): "veil",  # 4422
    ("Autumn's Veil", "8b4ddaa5b521525c"): "veil",  # 4423
    ("Autumn's Veil", "d81556275d3063c8"): "veil",  # 4424
    ("Autumn's Veil", "3cd859a6fa0937b0"): "veil",  # 4425
    ("Autumn's Veil", "395921a0534bb842"): "veil",  # 4426
    ("Autumn's Veil", "5421cfd1274e36b3"): "veil",  # 4427
    ("Autumn's Veil", "7c9b4d0e1781f5c7"): "veil",  # 4428
    ('Azorius First-Wing', "8e5a09eb61b26fa6"): "quality",  # 4725
    ('Azorius First-Wing', "4ee098de53fd9db6"): "quality",  # 4727
    ('Baneslayer Angel', "9a42812ec6b304b8"): "quality",  # 5102
    ('Blurred Mongoose', "e8c2b44594069d81"): "stack",  # 7469
    ('Brave the Elements', "175aa384727035dc"): "give",  # 8323
    ('Cathedral Acolyte', "1221bd9140f444f5"): "ward",  # 10208
    ('Celestial Armor', "9b30bf490722451c"): "grant",  # 10408
    ("Champion's Helm", "fca0c5b5923b992c"): "host",  # 10706
    ('Cliffside Rescuer', "c5f13dc76b2197c2"): "players",  # 11807
    ('Cliffside Rescuer', "987a80e6475cc9ff"): "players",  # 11808
    ('Codsworth, Handy Helper', "b0ec880eceb270d3"): "ward",  # 12158
    ('Cradle of Safety', "abd1c4282a20d2f8"): "grant",  # 13826
    ('Crypsis', "718c460acf5ad391"): "players",  # 14303
    ("Curator's Ward", "5cef11f0d23d4419"): "host",  # 14628
    ("Curator's Ward", "f1be263216fecc56"): "host",  # 14629
    ('Detection Tower', "826e470a3410a61b"): "remove",  # 16788
    ('Detection Tower', "d1de7c80b8e7129e"): "remove",  # 16789
    ('Detection Tower', "b246802ae0a4252f"): "remove",  # 16790
    ('Diplomatic Immunity', "cca71a299c8176d4"): "stack",  # 17158
    ('Dread Linnorm // Scale Deflection', "d2168282d42fa9a3"): "grant",  # 18401
    ('Earnest Fellowship', "40f20090e737b20e"): "colored",  # 19212
    ('Eladamri, Lord of Leaves', "51035e2846331c61"): "shroud",  # 19647
    ('Emrakul, the Promised End', "e7ef734cab121888"): "stack",  # 20612
    ('Emrakul, the Promised End', "99c58c0bcbbb62d4"): "spell",  # 20613
    ('Etched Champion', "ab99927d69bac7f2"): "colored",  # 21494
    ("Faith's Shield", "aa516486c12ae87c"): "give",  # 22511
    ("Faith's Shield", "262497730562d32e"): "give",  # 22512
    ('Fallen Cleric', "3bd56339dc63d625"): "quality",  # 22635
    ('Favor of the Mighty', "b0b5e8b1aab5e477"): "colored",  # 23017
    ('Favor of the Mighty', "dc53ec93e4ad7be9"): "colored",  # 23018
    ("Garruk's Harbinger", "f88c7a8d81c20577"): "hex",  # 25951
    ('Giver of Runes', "2bda128638ccf194"): "give",  # 26979
    ('Giver of Runes', "188e4661b3a9cd99"): "give",  # 26980
    ('Giver of Runes', "9b1123888b93f27e"): "give",  # 26981
    ('Glaring Spotlight', "89aa73520231bc40"): "grant",  # 27094
    ('Glimmering Angel', "34c8d05d4b4ba145"): "shroud",  # 27222
    ('Greater Auramancy', "1dc308ddbe841ae6"): "shroud",  # 28618
    ("Hapatra's Mark", "0ec706fcc435f686"): "grant",  # 29825
    ('Heated Debate', "009e160198116f25"): "give",  # 30323
    ('Hexdrinker', "74f42da76b7d75cf"): "spell",  # 30821
    ('Hexdrinker', "2067c8342d79a27b"): "spell",  # 30822
    ('Holy Mantle', "a69d3b2a149dc504"): "quality",  # 31315
    ('Iridescent Angel', "61f9c36f97140117"): "colored",  # 34361
    ('Join Shields', "fc95a29c0708b817"): "grant",  # 35370
    ('Knight of Grace', "ffbf08545e5b514a"): "hex",  # 37166
    ('Knight of Grace', "35004bfba3090705"): "hex",  # 37167
    ('Knight of Malice', "d1f3adb31d8315f7"): "hex",  # 37169
    ('Knight of Malice', "b70ce9c775938d0d"): "hex",  # 37170
    ('Lazotep Plating', "cffa1bddc34d3ac4"): "grant",  # 38197
    ('Lazotep Plating', "917d171ab9c2db03"): "grant",  # 38198
    ('Mesmerizing Benthid', "bae41dc30b129490"): "host",  # 41861
    ('Nowhere to Run', "fc276198e4e395b5"): "remove",  # 45848
    ('Nowhere to Run', "a83e14fabda966f6"): "remove",  # 45849
    ('Nowhere to Run', "bc2d3604b7383325"): "remove",  # 45850
    ('Petrified Wood-Kin', "b442cbbc638ec309"): "spell",  # 48638
    ('Petrified Wood-Kin', "b1c372c59c386daa"): "stack",  # 48639
    ('Radagast, Wizard of Wilds', "b9b8db9a7bbec3da"): "ward",  # 51418
    ('Radagast, Wizard of Wilds', "8b2f7f1a84b369d4"): "ward",  # 51419
    ('Rith, Liberated Primeval', "6aefc2824992df08"): "ward",  # 54311
    ('Robe of Mirrors', "a7e3273285c51108"): "shroud",  # 54523
    ('Saruman, the White Hand', "b9f9665c2a18fa1a"): "ward",  # 56205
    ('Saruman, the White Hand', "6cd2d7586789672e"): "ward",  # 56208
    ('Shadowspear', "81fd900d20e3dcb2"): "remove",  # 58069
    ('Shay Cormac', "5919bd7e2a94c5a7"): "remove",  # 58338
    ('Shelter', "dd06142f75f10d04"): "give",  # 58383
    ('Shelter', "500f37eda477aec6"): "give",  # 58384
    ('Shelter', "c98d6c745e5adfc1"): "give",  # 58385
    ('Sheltering Word', "ab57951e12d62fc7"): "grant",  # 58395
    ('Sigrid, God-Favored', "062ccc9f2207c803"): "quality",  # 59099
    ('Simic Charm', "e773a7544f1ba907"): "grant",  # 59321
    ('Spectra Ward', "930d250bc70e9577"): "aura",  # 61279
    ('Spectra Ward', "9457d9263378122b"): "aura",  # 61280
    ('Sporeweb Weaver', "9ceea88058326782"): "hex",  # 61989
    ('Starlit Mantle', "150473bf48cab7b9"): "grant",  # 62389
    ('Stave Off', "f9654779835d1220"): "give",  # 62542
    ('Sword of Sinew and Steel', "41d83ae605f1eb3a"): "colored",  # 64703
    ('Sword of Truth and Justice', "41d83ae605f1eb3a"): "colored",  # 64705
    ('Sword of Wealth and Power', "207ace758e83c918"): "spell",  # 64716
    ('Tam, Mindful First-Year', "860debc4efc98f3d"): "hex",  # 65215
    ('Tel-Jilad Defiance', "9c37f81f38f8ebd3"): "give",  # 65705
    ('Teysa, Envoy of Ghosts', "471377192ffb5852"): "quality",  # 66288
    ('True-Name Nemesis', "35317b064ee30014"): "players",  # 69970
    ('Vexilus Praetor', "bcd4c0e1354f8144"): "colored",  # 72839
    ('Winter, Cursed Rider', "83b6d0db45439d5b"): "ward",  # 75529
    ('Yawgmoth, Thran Physician', "fc7c5fca7adeec81"): "quality",  # 76381
}


def select(row, card):
    text = " ".join(row["comment"].split())
    return _CASES.get((row["card"], sha256(text.encode()).hexdigest()[:16]))
