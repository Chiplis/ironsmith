"""Named damage effects and exact ruling clauses."""
from hashlib import sha256

CASES = {
    ('Avacyn, Guardian Angel', "80348301c5287473"): "angel",  # 4450
    ('Avacyn, Guardian Angel', "aed6e9d3aef3a91a"): "angel",  # 4451
    ('Avacyn, Guardian Angel', "c38c755030c36f78"): "angel",  # 4452
    ('Avacyn, Guardian Angel', "99fb5724e62dcdea"): "angel",  # 4453
    ('Avacyn, Guardian Angel', "d77a941ea2a57b3a"): "angel",  # 4454
    ('Hedron-Field Purists', "379e74dc8df3fd13"): "purists",  # 30381
    ('Hedron-Field Purists', "a1128bc7061efddf"): "purists",  # 30383
    ('Hedron-Field Purists', "0b68a4a435fefd1c"): "purists",  # 30385
    ('Hedron-Field Purists', "e02d0f34642e4083"): "purists",  # 30386
    ('Hedron-Field Purists', "4ae19a3a7a590abd"): "purists",  # 30387
    ('Nine Lives', "7ee87a74fec3b22e"): "lives",  # 45452
    ('Nine Lives', "b4b430e33bfc9c16"): "lives",  # 45453
    ('Nine Lives', "e8b7280aaff8393b"): "lives",  # 45454
    ('Nine Lives', "ae3ced68492c0918"): "lives",  # 45455
    ('Nine Lives', "c444cbfc6426bb28"): "lives",  # 45456
    ('Bandage', "531513e55482009f"): "draw",  # 5061
    ('Festival of the Guildpact', "31e66fb7d0d53081"): "draw",  # 23452
    ('Withstand', "224da05fa03b6b57"): "draw",  # 75693
    ('Dazzling Reflection', "f72937f8485c51c2"): "draw",  # 15668
    ('Dazzling Reflection', "f3645b6d7eac67f0"): "draw",  # 15669
    ('Orbs of Warding', "c298c73403824895"): "layers",  # 47071
    ('Shield of the Realm', "113258afecb8458c"): "layers",  # 58473
    ('Shield of the Realm', "d1a813305df2874b"): "layers",  # 58475
    ('Shield of the Avatar', "26f6f96efed44e98"): "layers",  # 58469
    ('Temple Altisaur', "c0c8df27667307e4"): "layers",  # 65798
    ('Thunderstaff', "3ee0371110420b2e"): "layers",  # 68443
    ("Urza's Armor", "86c380fb8ab47130"): "layers",  # 71797
    ('Solitary Confinement', "71eb078c649630bc"): "layers",  # 60629
    ('Tresserhorn Skyknight', "b5a0687b093d6ea4"): "layers",  # 69717
    ("Lithomancer's Focus", "a757890dc57a7ac6"): "layers",  # 39162
    ('Gloom Surgeon', "861944cc5b22d5c3"): "combat",  # 27363
    ('Oathsworn Knight', "730947d4259f5981"): "combat",  # 46147
    ('Undergrowth Champion', "8a17c7db29cdc793"): "combat",  # 71204
    ('Woolly Razorback', "7c3231b799239f69"): "combat",  # 75910
    ('Woolly Razorback', "8ac7fe0f7a3d410e"): "combat",  # 75911
    ('Rescue Retriever', "4d84033f38b8cfdf"): "combat",  # 53299
    ('Samite Censer-Bearer', "e2a993d898ae0652"): "shields",  # 55836
    ('Selfless Squire', "7289470b41611f0c"): "shields",  # 57520
    ('Selfless Squire', "0cf7244717068cc0"): "shields",  # 57521
    ('Test of Faith', "6da037c5c19d1ae4"): "shields",  # 66219
    ('Ethersworn Shieldmage', "dfbee2833c19deb1"): "shields",  # 21587
    ('Emmara Tandris', "81b82ac57e6c5256"): "shields",  # 20537
    ('Emmara Tandris', "ba9ae7275f25590b"): "shields",  # 20538
    ('Delaying Shield', "017918865281da7e"): "unpreventable",  # 16349
    ('Divine Presence', "57e6ef1148924de3"): "unpreventable",  # 17579
    ('Excruciator', "241a96039120fa2e"): "unpreventable",  # 21867
    ('Excruciator', "d65d2cfbb65211f5"): "unpreventable",  # 21869
    ('Force Bubble', "780eb04bf92466c9"): "unpreventable",  # 24709
    ('Phyrexian Hydra', "59cef09c954ab7be"): "unpreventable",  # 48904
    ('Unstable Footing', "1bff64d48b36af2d"): "unpreventable",  # 71583
    ('Unstable Footing', "5db146cd2b37dbc6"): "unpreventable",  # 71584
    ('Combust', "bcb617c87abcb5b2"): "unpreventable",  # 12437
    ('Combust', "7a9f34f84b3c400e"): "unpreventable",  # 12439
    ('Combust', "224db58c61b4f015"): "unpreventable",  # 12441
    ('Sunspine Lynx', "c4ae52a3d31b4ebd"): "unpreventable",  # 64188
    ('Questing Beast', "3ad5b4b1ac8fb0c3"): "unpreventable",  # 51263
}


def select(row, card):
    digest = sha256(row["comment"].encode()).hexdigest()[:16]
    return CASES.get((row["card"], digest))
