"""Lethal damage, simultaneous SBA deaths, excess and damage sources."""
from hashlib import sha256


_CASES = {
    ('Aegar, the Freezing Flame', "f9010b30d57f985f"): "excess",  # 659
    ('Aettir and Priwen', "1c2e9d206582959a"): "marked",  # 1042
    ('Agate Assault', "672576b5d88ff963"): "exile",  # 1073
    ('Ajani Resolute', "ab70fe5c0922acf5"): "gain",  # 1290
    ('Ajani, Strength of the Pride', "ab70fe5c0922acf5"): "gain",  # 1355
    ('Anger of the Gods', "c2affdfcb37318f2"): "exile",  # 2418
    ('Bastion of Remembrance', "ac85beca6862b42a"): "loss",  # 5485
    ('Bellowing Aegisaur', "f7a8e727a274384b"): "pair",  # 5925
    ("Betrayer's Bargain", "ba0f4c9957764043"): "exile",  # 6204
    ('Bleed Dry', "0e3c7c25efbb8e58"): "exile",  # 6765
    ('Body of Knowledge', "1206059330062aaf"): "impact",  # 7518
    ('Bot Bashing Time', "7f606d77cf4c9a3c"): "exile",  # 8053
    ('Bottle-Cap Blast', "99653f6e89e5ecc8"): "excess",  # 8068
    ('Brutal Expulsion', "23d23720e7b49ae6"): "exile",  # 8903
    ('Burn from Within', "fecf1243a3c82e88"): "exile",  # 9056
    ('Burn from Within', "142ebee446710334"): "exile",  # 9057
    ('Burn from Within', "198e8cb01bdd0958"): "exile",  # 9058
    ('Canopy Stalker', "92b7b6f1217bb180"): "loss",  # 9636
    ('Cecil, Dark Knight // Cecil, Redeemed Paladin', "0e109c68cd868d23"): "impact",  # 10378
    ('Champion of the Flame', "eb1c617c9b0fd8cf"): "marked",  # 10689
    ('Chandra, Awakened Inferno', "b59847be12a82e04"): "exile",  # 10788
    ('Chandra, Awakened Inferno', "8cb2141a645c185e"): "exile",  # 10792
    ('Charnelhoard Wurm', "60ecb979395be22a"): "impact",  # 11069
    ('Chevill, Bane of Monsters', "8387351436bb02bc"): "loss",  # 11161
    ('Cliffrunner Behemoth', "4d06fd06da72c73d"): "contact",  # 11806
    ('Contest of Claws', "118adb508460b1f9"): "excess",  # 13150
    ('Conviction', "5d5d65f670ef1043"): "marked",  # 13202
    ('Crush the Weak', "704643613f2a1a92"): "exile",  # 14283
    ('Deathbringer Thoctar', "bf4fa3981969e078"): "pair",  # 15916
    ('Deathless Knight', "6e7496c280214f64"): "gain",  # 15943
    ("Dromoka's Command", "a84ee3e329c0246c"): "fight",  # 18628
    ("Elspeth's Smite", "a281b9afce5608f7"): "exile",  # 20086
    ("Erebos's Titan", "27139a690250222c"): "marked",  # 21152
    ('Eternal Thirst', "eec136b6db434cdf"): "pair",  # 21516
    ('Excalibur II', "889d562725736def"): "gain",  # 21825
    ('Fanged Flames', "43cba2694f746742"): "exile",  # 22760
    ('Fell Shepherd', "bdcbae10fd430701"): "impact",  # 23295
    ('Flame-Blessed Bolt', "dd15de522e93702b"): "exile",  # 24103
    ('Flaying Tendrils', "d5a59e50b73f0052"): "exile",  # 24327
    ('Grismold, the Dreadsower', "749b0146d5cfedf1"): "pair",  # 28912
    ('Gunner Conscript', "7ba41495d0698b44"): "marked",  # 29349
    ('Hammer of Nazahn', "7ca74c355152d3a0"): "marked",  # 29750
    ('Heavenly Blademaster', "0a1ca69099cb1462"): "marked",  # 30335
    ('Honor Troll', "487d1967e1069680"): "marked",  # 31351
    ('Incendiary Flow', "5fbea80e41a453ad"): "exile",  # 32731
    ('Incendiary Oracle', "d36efcc42c877a91"): "contact",  # 32732
    ('Incendiary Oracle', "14916984b6eb52d9"): "contact",  # 32733
    ('Indestructibility', "426bc9b594428cda"): "marked",  # 32837
    ("Jace's Phantasm", "f5f8d8ee2d4ac62e"): "pair",  # 34751
    ('Judith, the Scourge Diva', "80587471769d4006"): "loss",  # 35542
    ('Kaervek, the Spiteful', "cb1fd949c4548043"): "marked",  # 35746
    ('Keeper of Fables', "c7207c66e071866c"): "impact",  # 36341
    ('Kudo, King Among Bears', "bd22b6bf734f29ae"): "marked",  # 37680
    ('Light of Promise', "b7dcdf083824d9e8"): "gain",  # 38813
    ('Light of the Legion', "368438e4b314747a"): "pair",  # 38816
    ('Magma Spray', "434edad493b28788"): "exile",  # 40296
    ('Malicious Malfunction', "7f3d398c6a247b0a"): "exile",  # 40563
    ('Massacre Wurm', "6ad93b3693e85a51"): "loss",  # 41183
    ('Mausoleum Harpy', "ed763584174ab0c1"): "pair",  # 41330
    ('Moon-Vigil Adherents', "d3e443a2f6aec3e2"): "marked",  # 43505
    ('Muraganda Petroglyphs', "599e8c79d6086f94"): "marked",  # 43912
    ('Necromantic Thirst', "efede749d7473ce2"): "impact",  # 44740
    ('Necrotic Wound', "d993d5728be7cf5a"): "exile",  # 44787
    ('Ninth Bridge Patrol', "24785bb73a8ad11a"): "pair",  # 45492
    ('Nocturnal Feeder', "a0e8032dd9a9cf2d"): "loss",  # 45677
    ("Ob Nixilis's Cruelty", "4792427f54f5f245"): "exile",  # 46152
    ('Ohran Frostfang', "9ba31c863b6b4526"): "impact",  # 46472
    ('Pelt Collector', "84452d5a83bfb225"): "pair",  # 48376
    ('Perilous Myr', "f2782f26cf8468e6"): "loss",  # 48481
    ('Pitchburn Devils', "83cdc734506ce9cb"): "loss",  # 49214
    ('Puncturing Blow', "4a3c45df629b11c4"): "exile",  # 50785
    ('Pyrewild Shaman', "8faba9bbd6a7dbb7"): "impact",  # 50964
    ('Reduce to Ashes', "d2e8016e4b32e41e"): "exile",  # 52782
    ('Retaliator Griffin', "378bafc6f8f0107d"): "impact",  # 53541
    ('Revenant', "5c5245b597ebbc74"): "pair",  # 53668
    ('Seafloor Oracle', "6a5039d64d77b425"): "impact",  # 57055
    ('Serpentine Spike', "63c3059864a5f1f1"): "exile",  # 57774
    ('Setessan Tactics', "95687152fa2c5f87"): "fight",  # 57862
    ('Shadowspear', "98f9cbe5533eb726"): "marked",  # 58068
    ('Shay Cormac', "8a17f2698125857b"): "marked",  # 58337
    ('Silumgar Scavenger', "21a59f74416df107"): "pair",  # 59194
    ('Smite the Deathless', "326fb4b41b805ec2"): "exile",  # 60267
    ('Smite the Deathless', "bade8a1a1d8f3d0a"): "exile",  # 60268
    ('Smite the Deathless', "dcc4849814bc12cf"): "exile",  # 60269
    ('Soulcatcher', "1975b91bd58ff5b0"): "pair",  # 61040
    ('Sparring Construct', "8d4676283f6d66eb"): "pair",  # 61208
    ('Spinal Centipede', "b654134e5081e6cd"): "pair",  # 61652
    ('Spirit of Malevolence', "b75d29156060fb05"): "loss",  # 61770
    ('Spiteful Prankster', "e8504dccee8ee447"): "loss",  # 61837
    ('Startling Development', "d48ee4926eae0649"): "marked",  # 62485
    ('Steadfast Sentry', "d7150ade434c7be7"): "pair",  # 62567
    ('Sulfur Elemental', "f16b3e471af6536f"): "marked",  # 63665
    ('Suplex', "acca9ffe205b1fa4"): "exile",  # 64208
    ('Syr Carah, the Bold', "06e7d370a772606b"): "impact",  # 64928
    ('Tattered Mummy', "ab7512f30e16abb9"): "loss",  # 65440
    ('The Fire Nation Drill', "fd63fdba868e36ba"): "marked",  # 66905
    ('Thelon of Havenwood', "6a7f9d0de85c0996"): "marked",  # 67692
    ("Thieves' Guild Enforcer", "28afdf7ce65a9f40"): "contact",  # 67805
    ('Torch the Tower', "3a096f420f4c54b9"): "exile",  # 69166
    ('Torch the Witness', "8c898c3faaf2bb52"): "excess",  # 69170
    ('Touch of the Void', "55651343d3b7ebb6"): "exile",  # 69255
    ('Toxic Iguanar', "ba66ee1c0608d22d"): "contact",  # 69322
    ('Tuvasa the Sunlit', "eb3ec499bed5c4e2"): "marked",  # 70225
    ('Ukkima, Stalking Shadow', "f9e7cc8a86210fe0"): "loss",  # 70834
    ('Underworld Fires', "8453dcd65a10e25b"): "exile",  # 71285
    ('Vindictive Vampire', "9f0b2317284b87ee"): "loss",  # 73086
    ('Voracious Hydra', "41701f2ff1d0e246"): "fight",  # 73858
    ('Wight of Precinct Six', "6bab09a6e5a46314"): "pair",  # 75118
    ('Zilortha, Strength Incarnate', "9747fe76ff457698"): "marked",  # 76803
    ('Zilortha, Strength Incarnate', "b3ed319adf95f072"): "marked",  # 76805
    ('Zilortha, Strength Incarnate', "a487cbeea874faad"): "marked",  # 76806
}


def select(row, card):
    text = " ".join(row["comment"].split())
    return _CASES.get((row["card"], sha256(text.encode()).hexdigest()[:16]))
