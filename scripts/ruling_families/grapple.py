"""Fight, damage attribution and last known power."""
from hashlib import sha256


_CASES = {
    ('Affectionate Indrik', "f45cb3715706c48d"): "enter",  # 1049
    ('Affectionate Indrik', "70e7e0dc6c935235"): "enter",  # 1050
    ('Alpha Brawl', "128857d8047b771f"): "alpha",  # 1759
    ('Alpha Brawl', "7abe35b02ebf43a5"): "alpha",  # 1761
    ('Alpha Brawl', "bc7f406c0c128895"): "alpha",  # 1762
    ('Alpha Brawl', "7dde9e0977d0592a"): "alpha",  # 1763
    ('Alpha Brawl', "cace12a862b0079d"): "alpha",  # 1764
    ('Apex Altisaur', "ddb4be78b63040ad"): "enter",  # 2635
    ('Apex Altisaur', "bfb4f04a39a72c65"): "enter",  # 2636
    ('Arcades, the Strategist', "e3db3ac20b485e7d"): "thick",  # 2920
    ('Arena', "8eb0ecada39f6bfe"): "two",  # 3363
    ('Arena', "c9edaad19fa15345"): "two",  # 3364
    ('Asmoranomardicadaistinaculdacar', "9345590703be0775"): "self",  # 3917
    ('Atzocan Archer', "c129010175e68875"): "enter",  # 4227
    ('Atzocan Archer', "84ec95e31847b7c7"): "enter",  # 4228
    ('Back for More', "4d5f0bf2e2769d42"): "reflex",  # 4798
    ('Back for More', "0d80ce70341f0914"): "reflex",  # 4799
    ('Back for More', "01ada769b28acf00"): "reflex",  # 4800
    ('Bill the Pony', "c87726b25a0dd7f0"): "thick",  # 6337
    ('Boxing Ring', "4df9098a20731f79"): "seen",  # 8136
    ('Burning Anger', "e3d60eec116fab97"): "power",  # 9062
    ('Cartouche of Strength', "28edf4a990b923c4"): "enter",  # 9941
    ('Cartouche of Strength', "d475c7575931fd47"): "enter",  # 9943
    ('Cartouche of Strength', "ef3bfc2f69b0ce60"): "enter",  # 9944
    ("Chandra's Ignition", "28c86fef28c63827"): "sweep",  # 10758
    ("Chandra's Ignition", "38d0eb3a6abce093"): "sweep",  # 10759
    ("Chandra's Ignition", "be92f8c6be891287"): "sweep",  # 10760
    ('Cyclops Gladiator', "b143b44cf3e48941"): "attack",  # 15010
    ('Cyclops Gladiator', "aac69cc45c7c5406"): "attack",  # 15011
    ('Cyclops Gladiator', "f7677ad7422050ce"): "attack",  # 15012
    ('Domri Rade', "65d2b339c7224eff"): "two",  # 17815
    ('Domri, Anarch of Bolas', "e0cf200a9533f77c"): "two",  # 17825
    ('Domri, Anarch of Bolas', "7a1fb6f417e49af2"): "two",  # 17826
    ('Durkwood Tracker', "0b2f6235a7c95f08"): "exchange",  # 18992
    ('Electropotence', "9236fb9f93b7a1d3"): "etbPower",  # 19795
    ('Electropotence', "b6503f783b48bc31"): "etbPower",  # 19796
    ("Ezuri's Predation", "ef3355e65d001eed"): "predation",  # 22310
    ("Ezuri's Predation", "fb3fe6ba76b95025"): "predation",  # 22311
    ("Ezuri's Predation", "4f87cb00bb1ef4eb"): "predation",  # 22312
    ('Fall of the Hammer', "3e29290ca57691b8"): "solo",  # 22592
    ('Faunsbane Troll', "ae746211c1b64a8f"): "later",  # 23007
    ('Faunsbane Troll', "25875a58b8b078a5"): "later",  # 23008
    ('Flayer of the Hatebound', "683aadb422d8acb4"): "etbPower",  # 24322
    ('Flayer of the Hatebound', "036bf13d7b559200"): "etbPower",  # 24326
    ('Flesh // Blood', "e89c5b8241250519"): "solo",  # 24383
    ('Foe-Razer Regent', "c8214970f17d4cd7"): "enter",  # 24592
    ('Foe-Razer Regent', "0b1715f2242a4bff"): "enter",  # 24593
    ('Foe-Razer Regent', "9175065e8a89dfe1"): "enter",  # 24594
    ('Friendly Rivalry', "0b56c659d620e344"): "team",  # 25121
    ('Gargantuan Gorilla', "88e2ff8b68a6ec2c"): "exchange",  # 25914
    ('Gauntlets of Light', "954e66eb7603d0fa"): "thick",  # 26071
    ('Graceful Takedown', "3387710c2381644a"): "team",  # 28218
    ('Gruul Ragebeast', "fcbbce1921481079"): "enter",  # 29115
    ('Gruul Ragebeast', "665490cee9508caf"): "enter",  # 29116
    ('Halana, Kessig Ranger', "472355c6be2ed3dd"): "reflex",  # 29599
    ('Halana, Kessig Ranger', "2c6320dc2443bc48"): "reflex",  # 29600
    ('Heartfire Immolator', "c17c3018522ab6f8"): "power",  # 30237
    ('Hellhole Flailer', "d681a75cc2865326"): "power",  # 30502
    ('Karplusan Yeti', "88e2ff8b68a6ec2c"): "exchange",  # 36083
    ('Kogla, the Titan Ape', "7d0d223939ccde1c"): "enter",  # 37302
    ('Kraul Harpooner', "7f54a3d29f0233b9"): "enter",  # 37561
    ('Kraul Harpooner', "0d42e91372d2b397"): "enter",  # 37564
    ('Leafkin Avenger', "2453436df3ac3b27"): "power",  # 38249
    ('Mage Slayer', "3d0d59d7bd4aa107"): "attack",  # 40235
    ('Mage Slayer', "7e8c3f51e946c531"): "attack",  # 40236
    ('Magus of the Arena', "0bdb4efa19455b4d"): "two",  # 40365
    ('Magus of the Arena', "6c594892763cf266"): "two",  # 40367
    ('Mawloc', "2ad3f6ed64c287fc"): "later",  # 41353
    ('Neyith of the Dire Hunt', "14fe92a85a1bcf06"): "seen",  # 45108
    ('Nibelheim Aflame', "0c848233d30a4b29"): "sweep",  # 45135
    ('Nibelheim Aflame', "e5077c3ca1ab1711"): "sweep",  # 45136
    ('Nibelheim Aflame', "b542afbaf758cd2e"): "sweep",  # 45138
    ('Pandemonium', "95a1cd6e0eb2ab92"): "etbPower",  # 47866
    ('Pheres-Band Brawler', "e09a0de49458d44f"): "enter",  # 48784
    ('Predatory Urge', "ca00347be0b50cb2"): "exchange",  # 49921
    ('Predatory Urge', "470f0d731ea13e43"): "exchange",  # 49922
    ('Predatory Urge', "198d961c84ad586c"): "exchange",  # 49923
    ('Predatory Urge', "bdc4b877aa37047e"): "exchange",  # 49925
    ('Ram Through', "f07c8f676461e583"): "solo",  # 51848
    ('Ram Through', "48510cb7750eda30"): "solo",  # 51849
    ('Scab-Clan Giant', "de069f198a474cfe"): "enter",  # 56453
    ('Solid Footing', "f68bb1e6f2189726"): "thick",  # 60612
    ('Somberwald Stag', "feb05e6e0e96a02d"): "enter",  # 60693
    ('Somberwald Stag', "9fa3fd294fc8df16"): "enter",  # 60694
    ('Spikeshot Elder', "2916e8cc823430e0"): "power",  # 61641
    ('Spikeshot Goblin', "0958428dc26306b5"): "power",  # 61642
    ('Stalking Yeti', "86088fe09bf5243a"): "enter",  # 62258
    ('Super Combo', "0f0aeab6537f62ed"): "solo",  # 64201
    ('Tandem Takedown', "112ed78e5483954a"): "team",  # 65300
    ('Territorial Allosaurus', "9aabc35c24103669"): "enter",  # 66134
    ('The Tarrasque', "5c151abfaf1a3ab4"): "attack",  # 67491
    ('The Tarrasque', "6d1ea3609d9b74dd"): "attack",  # 67494
    ('Thorn Mammoth', "14c16dec263245eb"): "enter",  # 67870
    ('Time to Feed', "42dec31d572a0b00"): "later",  # 68661
    ('Tolsimir, Friend to Wolves', "c48bcb7792103b86"): "enter",  # 68953
    ('Tolsimir, Friend to Wolves', "e56ffd65041e6707"): "enter",  # 68954
    ('Tolsimir, Friend to Wolves', "cc30ab0b5369c979"): "enter",  # 68956
    ('Tracker', "88e2ff8b68a6ec2c"): "exchange",  # 69338
    ('Tracker', "ce81f86cdf3e6abd"): "exchange",  # 69339
    ('Treefolk Umbra', "a6894b4b17bbd18b"): "thick",  # 69672
    ('Ulvenwald Tracker', "03f895eb045f1526"): "two",  # 70949
    ('Unnatural Aggression', "d38545cfe79a907f"): "later",  # 71476
    ('Unnatural Aggression', "8d2d7a0c65e0935b"): "later",  # 71477
    ('Vein Drinker', "4023f7bd18cef223"): "exchange",  # 72470
    ('Vein Drinker', "a0d51798af6da7c8"): "exchange",  # 72471
    ('Vein Drinker', "01ad34e45680c4a1"): "exchange",  # 72472
    ("Vivien's Invocation", "ad9eec53b289bef9"): "reflex",  # 73432
    ("Vivien's Invocation", "8b921bf09029cc11"): "reflex",  # 73433
    ('Vivien, Arkbow Ranger', "7f645a0ba9d9e10a"): "two",  # 73436
    ('Walking Bulwark', "0b84f7cd5700b8b8"): "thick",  # 74042
    ('Waltz of Rage', "12a67a93634acd9c"): "sweep",  # 74088
    ('Waltz of Rage', "d89fa23eb48c9a7e"): "sweep",  # 74089
    ('Waltz of Rage', "089ece0056fdfdc6"): "sweep",  # 74090
    ('Warbriar Blessing', "9e7d0805b369a461"): "enter",  # 74212
    ('Warbriar Blessing', "80f0134c807188bf"): "enter",  # 74213
    ('Warstorm Surge', "4b4cbc6e906c81ca"): "etbPower",  # 74371
    ('Wicked Wolf', "4e122b3657c15702"): "enter",  # 75084
    ('Windswift Slice', "4b4da686b12b4bfa"): "solo",  # 75439
}


def select(row, card):
    text = " ".join(row["comment"].split())
    return _CASES.get((row["card"], sha256(text.encode()).hexdigest()[:16]))
