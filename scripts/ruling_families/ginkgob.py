"""Fortune through Fury, guarded by card and ruling text."""
from hashlib import sha256

CASES = {
    ("Fortune Teller's Talent", "9e2c3519c3e81f49"): "talent",  # 24915
    ("Fortune Teller's Talent", "665f7ebcafa2bc6b"): "talent",  # 24917
    ('Fortune, Loyal Steed', "71f6d444bfdf611b"): "steed",  # 24933
    ('Fortune, Loyal Steed', "a9c4a96a57c8069c"): "steed",  # 24935
    ('Fortune, Loyal Steed', "4911fc4288a599d0"): "steed",  # 24936
    ('Foul-Tongue Invocation', "1c9fd3b728d2d8c6"): "invocation",  # 24966
    ('Founding the Third Path', "97ab038d387142e6"): "third_path",  # 24984
    ('Fractal Harness', "f876f0e144b9dac7"): "harness",  # 25002
    ('Fractured Powerstone', "2fff2dee0e20c394"): "powerstone",  # 25018
    ('Francisco, Fowl Marauder', "fee6fde2c0eaf0c8"): "pirates",  # 25028
    ('Frostcliff Siege', "d175ff342d112937"): "pirates",  # 25304
    ("Frankenstein's Monster", "6f586d981a0ea40e"): "monster",  # 25039
    ('Frantic Firebolt', "e611820f437a5a96"): "frantic",  # 25040
    ('Frantic Inventory', "f7eab085ad66dff1"): "frantic",  # 25041
    ('Fraying Omnipotence', "7c63c7f74231dc50"): "half",  # 25060
    ('Fraying Omnipotence', "345d63dc6455198c"): "half",  # 25063
    ('Fraying Sanity', "756c05b82f0340c2"): "sanity",  # 25064
    ('Frenetic Sliver', "d70a8f188334d598"): "sliver",  # 25089
    ('Frenzied Fugue', "ef7015d443acdead"): "fugue",  # 25098
    ('Frenzied Fugue', "b04ffa7ff6ad69a1"): "fugue",  # 25099
    ('Frenzied Goblin', "a8cf0dc0fd72219d"): "goblin",  # 25100
    ('Frenzied Saddlebrute', "8a37ce4135f47ac4"): "saddle",  # 25108
    ("Freyalise's Winds", "1beb0e94ac031fe4"): "winds",  # 25117
    ('Friendly Neighborhood', "3ee5571e9147a0a2"): "friendly",  # 25120
    ("Frodo, Sauron's Bane", "8af05cbfca76b4ac"): "frodo",  # 25164
    ("Frodo, Sauron's Bane", "84892a0f29b72453"): "frodo",  # 25166
    ("Frodo, Sauron's Bane", "a425f97b450434e1"): "frodo",  # 25170
    ('From the Catacombs', "8c98db8640cd931f"): "corpse",  # 25238
    ('Frondland Felidar', "115d1ed9289aaa22"): "felidar",  # 25247
    ('Frondland Felidar', "56d26f0ebad8a29f"): "felidar",  # 25250
    ('Frontline Medic', "319aced544f2fb90"): "medic",  # 25273
    ('Frontline Strategist', "f57e4940a03599fd"): "strategist",  # 25277
    ('Frostwalk Bastion', "bac1470c9b04238d"): "bastion",  # 25321
    ('Frozen Aether', "90715d08db0c7ae3"): "frozen",  # 25329
    ('Frozen Aether', "05117f174512db83"): "frozen",  # 25330
    ('Fruit of the First Tree', "b12e3f9e48a661e2"): "fruit",  # 25338
    ('Full Flowering', "1a31dedca47b6f14"): "flower",  # 25369
    ('Full Flowering', "a12ae9de8161629f"): "flower",  # 25372
    ("Full Moon's Rise", "badafc160e842c3e"): "rise",  # 25379
    ('Fumiko the Lowblood', "225dc0b88aafe1a1"): "fumiko",  # 25393
    ('Fumulus, the Infestation', "cf9fddc41e4f1130"): "fum",  # 25396
    ('Funeral Room // Awakening Hall', "f8590b1703e32c85"): "fum",  # 25402
    ('Fungal Infection', "5655fcad532757c4"): "infection",  # 25435
    ('Fungus Sliver', "5743eee89b2d299c"): "fungus",  # 25442
    ('Fungusaur', "0f47e27634e18bff"): "fungus",  # 25443
    ('Funnel-Web Recluse', "2164b713d8baa3c1"): "funnel",  # 25445
    ('Furious Assault', "48da75fbc595628c"): "assault",  # 25447
    ('Furnace Celebration', "9121c168ba8706ac"): "celebrate",  # 25458
    ('Furnace of Rath', "700ef3f2fa7a9de7"): "furnace",  # 25466
    ('Furnace of Rath', "5a7aaf25fd3d31ee"): "furnace",  # 25467
    ('Furtive Courier', "cf6f4eb2b9b58fc8"): "courier",  # 25469
    ('Fury of the Horde', "ded22b0976f608f5"): "fury",  # 25493
}


def select(row, card):
    digest = sha256(row["comment"].encode()).hexdigest()[:16]
    return CASES.get((row["card"], digest))
