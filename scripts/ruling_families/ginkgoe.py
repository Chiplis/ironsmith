"""Giant Albatross through Glimmerpost, guarded by card and ruling text."""
from hashlib import sha256

CASES = {
    ('Giant Albatross', "24725118c1e3cc1e"): "giant_albatross",  # 26582
    ('Giant Albatross', "1f18b5c35500cf44"): "giant_albatross",  # 26583
    ('Giant Albatross', "26b35017e192d0ec"): "giant_albatross",  # 26584
    ('Giant Caterpillar', "8168cf1b8157088f"): "giant_caterpillar",  # 26595
    ('Giant Inheritance', "45ddfcfb33567633"): "giant_inheritance",  # 26614
    ('Giant Inheritance', "271ad879614f7efe"): "giant_inheritance",  # 26619
    ('Giant Oyster', "549d8c5017db1d1f"): "giant_oyster",  # 26645
    ('Giant Oyster', "709b7e21c876406d"): "giant_oyster",  # 26646
    ('Giant Oyster', "d6bfeb3cff4a3120"): "giant_oyster",  # 26647
    ('Giant Oyster', "be8812c36c856493"): "giant_oyster",  # 26648
    ('Giant Shark', "a3ae3da2b12f8ee1"): "giant_shark",  # 26650
    ('Giant Shark', "c0ac132c80ba7b6b"): "giant_shark",  # 26651
    ('Giant Shark', "b578d1239f87bed8"): "giant_shark",  # 26652
    ('Giant Slug', "1e02ad026f80af36"): "giant_slug",  # 26653
    ('Giant Slug', "cc7046059e5b72ba"): "giant_slug",  # 26654
    ('Giant Space Amoeba', "0afe2fe887e4b59c"): "giant_space_amoeba",  # 26656
    ('Giant Trap Door Spider', "9b71c8fef8812ce8"): "giant_trap_door_spider",  # 26662
    ('Giant Turtle', "ce057c7ca6681dbf"): "giant_turtle",  # 26664
    ("Giant's Amulet", "3a674fa64556d7c3"): "giants_amulet",  # 26665
    ("Giant's Skewer", "c4c83f6b3f39aa95"): "giants_skewer",  # 26673
    ('Giantbaiting', "ec4710e32dd78dc4"): "giantbaiting",  # 26677
    ('Gideon Blackblade', "86756d10144bccbd"): "gideon_blackblade",  # 26699
    ('Gideon Jura', "3b50975084e89660"): "gideon_jura",  # 26709
    ("Gideon's Avenger", "7aad063ee8e66f36"): "gideons_avenger",  # 26719
    ('Gift of Doom', "8656e3f74c0ac0e6"): "gift_of_doom",  # 26771
    ('Gift of Doom', "5a1bc09222f801f2"): "gift_of_doom",  # 26772
    ('Gift of Doom', "ce4e32f96f306a6c"): "gift_of_doom",  # 26773
    ('Gift of Doom', "60bbd3bba3f9692d"): "gift_of_doom",  # 26774
    ('Gift of Tusks', "9654ebddca2ea2eb"): "gift_of_tusks",  # 26789
    ('Gigantiform', "a19a17b378974295"): "gigantiform",  # 26797
    ('Gigantomancer', "d94ab6a7b5f40b58"): "gigantomancer",  # 26809
    ('Gigantoplasm', "f7975b437a11b013"): "gigantoplasm",  # 26815
    ('Gigantoplasm', "974f0aa80e3498b6"): "gigantoplasm",  # 26823
    ('Gilanra, Caller of Wirewood', "e57c2a2b67be4033"): "gilanra",  # 26838
    ('Gilanra, Caller of Wirewood', "9e5a3443910e570b"): "gilanra",  # 26839
    ('Gild', "e1bcbc11677cce67"): "gild",  # 26846
    ('Gilgamesh, Master-at-Arms', "c19d6286c139ca15"): "gilgamesh",  # 26867
    ('Gilgamesh, Master-at-Arms', "a43ec99415b3c7d4"): "gilgamesh",  # 26868
    ('Gilraen, Dúnedain Protector', "6126b4341bf2790f"): "gilraen",  # 26870
    ('Gimli, Mournful Avenger', "c009466e5fb3e03a"): "gimli",  # 26885
    ('Ginger, Queen of Sweets', "d11f488b733dd060"): "ginger",  # 26886
    ('Gisela, Blade of Goldnight', "8ae8bcac0c0c0e35"): "gisela",  # 26950
    ('Gisela, Blade of Goldnight', "03640d563a81c71e"): "gisela",  # 26952
    ('Gisela, the Broken Blade', "95e644799fa5267d"): "gisela",  # 26953
    ('Give // Take', "9d3d7a1c6555beca"): "give",  # 26978
    ('Gix, Yawgmoth Praetor', "923fada950067190"): "gix",  # 26987
    ('Gix, Yawgmoth Praetor', "02ea05bc35556550"): "gix",  # 26988
    ('Gixian Skullflayer', "857f0d800d23c737"): "gixian_skullflayer",  # 26989
    ('Glacian, Powerstone Engineer', "213fc56ff06eebea"): "glacian",  # 27027
    ('Glacian, Powerstone Engineer', "dd074b30d35bdfb4"): "glacian",  # 27030
    ('Glacierwood Siege', "3b16ec1694e0b830"): "glacierwood_siege",  # 27031
    ('Glacierwood Siege', "5f5475d92e18554f"): "glacierwood_siege",  # 27032
    ('Glamdring, Foe-hammer // Gleam of Death', "aa8064b3b27cffc9"): "glamdring",  # 27065
    ('Glamerdye', "8e68d8e85de26278"): "glamerdye",  # 27076
    ('Glamorous Outlaw', "003cc8bce29c453a"): "glamorous_outlaw",  # 27083
    ('Glass Asp', "51c31f26b3ef8439"): "glass_asp",  # 27096
    ('Glasspool Mimic // Glasspool Shore', "f4a5b03ebe6d4626"): "glasspool_mimic",  # 27119
    ('Gleam of Battle', "405e43948757995f"): "gleam_of_battle",  # 27158
    ('Gleeful Arsonist', "5831e9cbd4645b72"): "gleeful_arsonist",  # 27180
    ("Glen Elendra's Answer", "361eaaf7a86641b2"): "glen_elendras_answer",  # 27194
    ('Glimmerdust Nap', "522dad43b519db2d"): "glimmerdust_nap",  # 27219
    ('Glimmerpoint Stag', "4ca28089172ef51e"): "glimmerpoint_stag",  # 27225
    ('Glimmerpost', "09288e8555fada14"): "glimmerpost",  # 27227
}


def select(row, card):
    digest = sha256(row["comment"].encode()).hexdigest()[:16]
    return CASES.get((row["card"], digest))
