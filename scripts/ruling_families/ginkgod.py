"""Geistblast through Giada, guarded by card and ruling text."""
from hashlib import sha256

CASES = {
    ('Geistblast', "128095034de4c78f"): "geistblast",  # 26116
    ('Geistwave', "bb9372a734181e7e"): "geistwave",  # 26132
    ('Gelatinous Cube', "c50374444837162c"): "gelatinous_cube",  # 26136
    ('Gelid Shackles', "c0b167af281dd162"): "gelid_shackles",  # 26138
    ('Gemini Engine', "21819d7d027f46f4"): "gemini_engine",  # 26143
    ('Gemini Engine', "7e2f55d11f64bc0c"): "gemini_engine",  # 26144
    ('Gemini Engine', "37c3a88c18972e34"): "gemini_engine",  # 26145
    ('Gemini Engine', "005cddf7b42faddd"): "gemini_engine",  # 26146
    ('Gemstone Caverns', "7f873fc6642ba723"): "gemstone_caverns",  # 26161
    ('Gemstone Mine', "4877d73fb7a0c624"): "gemstone_mine",  # 26162
    ('General Kudro of Drannith', "ed0deef45fa84c14"): "general_kudro_of_drannith",  # 26180
    ('General Marhault Elsdragon', "cbd3575db2ac532d"): "general_marhault_elsdragon",  # 26183
    ("General's Enforcer", "ae008decc3ae2b07"): "generals_enforcer",  # 26188
    ('Generous Patron', "7383fcfaa3e94965"): "generous_patron",  # 26199
    ('Generous Patron', "83f5e2f9dbd102c2"): "generous_patron",  # 26200
    ('Generous Pup', "fc76a9d13655b589"): "generous_pup",  # 26207
    ('Genesis Device', "97fe15a9a5059abd"): "genesis_device",  # 26214
    ('Genesis Effect', "3e5c0201e437e280"): "genesis_effect",  # 26215
    ('Genesis Hydra', "45ef3c896da96599"): "genesis_hydra",  # 26217
    ('Genesis Hydra', "dbc7072683b460f6"): "genesis_hydra",  # 26218
    ('Genesis Storm', "25559cad1647f1de"): "genesis_storm",  # 26225
    ('Genesis Wave', "47a6b03b252e83ed"): "genesis_wave",  # 26240
    ('Geode Golem', "5ee13a4e671f5077"): "geode_golem",  # 26272
    ('Geode Golem', "dc9e16436e84c91c"): "geode_golem",  # 26276
    ("Geometer's Arthropod", "59a019cc6ea5b0c4"): "geometers_arthropod",  # 26303
    ("Geralf's Masterpiece", "aba2f34cdb2dcde7"): "geralfs_masterpiece",  # 26308
    ("Gerrard's Hourglass Pendant", "246e4bc026ac861c"): "gerrards_hourglass_pendant",  # 26320
    ('Gerrard, Weatherlight Hero', "7a8dbaa131c96b9b"): "gerrard",  # 26324
    ('Gerrard, Weatherlight Hero', "91ca2d74f58e4ae9"): "gerrard",  # 26325
    ('Get Out', "02d968c686672545"): "get_out",  # 26333
    ('Get a Leg Up', "29ad6751bd22ac83"): "get_a_leg_up",  # 26334
    ('Getaway Glamer', "6cb6b8f1f0024315"): "getaway_glamer",  # 26338
    ('Geth, Lord of the Vault', "e1596276a4b58968"): "geth",  # 26353
    ('Geyadrone Dihada', "b295a754e8d5bc58"): "geyadrone_dihada",  # 26356
    ('Geyadrone Dihada', "e87c55d7ce3d57a8"): "geyadrone_dihada",  # 26357
    ('Geyadrone Dihada', "3c5644a549c82546"): "geyadrone_dihada",  # 26358
    ('Ghalta the Immovable', "211d532680ce57d1"): "ghalta_the_immovable",  # 26378
    ('Ghastly Conscription', "6d256efabc055ef6"): "ghastly_conscription",  # 26400
    ('Ghastly Conscription', "996640fcacd21e48"): "ghastly_conscription",  # 26402
    ('Ghastly Demise', "ac9fd38d7375bbaf"): "ghastly_demise",  # 26407
    ('Ghirapur Orrery', "eb6084b8f26968a7"): "ghirapur_orrery",  # 26421
    ('Ghirapur Orrery', "59ef0ea432eacd69"): "ghirapur_orrery",  # 26424
    ("Ghired's Belligerence", "becc32987dae78f8"): "ghireds_belligerence",  # 26427
    ('Ghired, Conclave Exile', "9ef1194fd716a103"): "ghired",  # 26437
    ('Ghired, Mirror of the Wilds', "d15e471424a7be32"): "ghired",  # 26448
    ('Ghitu Fire', "08f8ac235dc5f3bd"): "ghitu_fire",  # 26464
    ('Ghitu Firebreathing', "4848e2d4bcf7f43c"): "ghitu_firebreathing",  # 26465
    ('Ghost of Ramirez DePietro', "460902541994f601"): "ghost_of_ramirez_depietro",  # 26501
    ('Ghost-Spider, Gwen Stacy', "35fe94495a4c9e70"): "ghostspider",  # 26509
    ('Ghostfire Blade', "0fc5d580449899ad"): "ghostfire_blade",  # 26516
    ('Ghostly Flame', "9146e0b79a463d7e"): "ghostly_flame",  # 26527
    ('Ghostly Flame', "14c8b34ae0c1468f"): "ghostly_flame",  # 26528
    ('Ghostly Flame', "81d06702d2063233"): "ghostly_flame",  # 26529
    ('Ghostly Pilferer', "c510799002aad85a"): "ghostly_pilferer",  # 26536
    ('Ghosts of the Innocent', "8eda2846628ef627"): "ghosts_of_the_innocent",  # 26543
    ('Ghosts of the Innocent', "b7e784663bdd7c8a"): "ghosts_of_the_innocent",  # 26544
    ('Ghosts of the Innocent', "9d0b9d3d29cdd248"): "ghosts_of_the_innocent",  # 26545
    ('Ghosts of the Innocent', "73f5a36d8ca14481"): "ghosts_of_the_innocent",  # 26546
    ('Ghoulflesh', "0cca9d9d63393716"): "ghoulflesh",  # 26561
    ("Ghouls' Night Out", "2b629b30e70b5e82"): "ghouls_night_out",  # 26574
    ('Ghyrson Starn, Kelermorph', "e973e9277e2b2b88"): "ghyrson_starn",  # 26579
    ('Giada, Font of Hope', "afd92353a564fac4"): "giada",  # 26580
}


def select(row, card):
    digest = sha256(row["comment"].encode()).hexdigest()[:16]
    return CASES.get((row["card"], digest))
