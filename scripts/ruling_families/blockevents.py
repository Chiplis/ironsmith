"""Block declarations, trigger multiplicity and later changes."""
from hashlib import sha256


_CASES = {
    ('Acolyte of the Inferno', "f18ed57f7ffd1244"): "attack",  # 407
    ('Acolyte of the Inferno', "552ff72aaa093d51"): "attack",  # 408
    ("Alchemist's Vial", "79d646ebe9bc076c"): "late",  # 1530
    ('Arrogant Bloodlord', "1a313ec956e7a76b"): "delayed",  # 3609
    ('Arrogant Bloodlord', "104c9437ef8700f6"): "delayed",  # 3610
    ('Arrogant Bloodlord', "25e7664fc6bac71a"): "delayed",  # 3611
    ('Ashmouth Hound', "7f7224e652b1a48c"): "attack",  # 3888
    ('Baneblade Scoundrel // Baneclaw Marauder', "0b6e19b2bdbb7c08"): "attack",  # 5089
    ('Barreling Attack', "3e135cea46663d41"): "attack",  # 5308
    ('Blindblast', "8daf4b503e5d7389"): "late",  # 6912
    ("Briber's Purse", "ed5f5e20931ec276"): "late",  # 8507
    ('Brimaz, King of Oreskos', "062d85f6fa3aaa05"): "defend",  # 8618
    ('Brimaz, King of Oreskos', "80bffe2135491c26"): "defend",  # 8620
    ('Carnage Gladiator', "589327d2687606e5"): "defend",  # 9835
    ('Carnage Gladiator', "3a33f7cb94cf3dba"): "defend",  # 9836
    ('Chillerpillar', "e5eb2071f87fa1db"): "late",  # 11202
    ('Choking Vines', "2ce8eaa0432b8ff3"): "added",  # 11297
    ('Choking Vines', "8ecbbfcdd0b67c36"): "added",  # 11300
    ('Chromium, the Mutable', "a10dece6d96c6d93"): "late",  # 11378
    ('Cyclops Tyrant', "2a0c5f94b1e9f300"): "late",  # 15015
    ('Dromosaur', "b742e108b887f62e"): "attack",  # 18640
    ('Dusk Urchins', "4ec356306e1a0614"): "defend",  # 19044
    ('Dusk Urchins', "54ac7c7e3c1ce7fd"): "defend",  # 19045
    ('Echo Circlet', "7d8953e2814fbb8e"): "defend",  # 19384
    ('Endbringer', "88bf44a57657cbc8"): "late",  # 20695
    ('Engulfing Slagwurm', "f64571c7557379f0"): "attack",  # 20829
    ('Engulfing Slagwurm', "55854888ea2dbbd5"): "attack",  # 20832
    ('Entourage of Trest', "a195d83ec4238dd3"): "defend",  # 20973
    ('Entourage of Trest', "c9b140d434c52303"): "defend",  # 20974
    ('Escaped Null', "667c951eb556d348"): "attack",  # 21308
    ("Ezuri's Archers", "acc783996a7099ed"): "defend",  # 22309
    ('Favor of the Woods', "4d25c2ad7ee73968"): "defend",  # 23023
    ('Five-Alarm Fire', "d2a9bc492d968146"): "fire",  # 24079
    ('Flash Foliage', "81e6470b5813bd00"): "added",  # 24260
    ('Flash Foliage', "2990f09b598b8734"): "added",  # 24261
    ('Frostpeak Yeti', "a60a6c7b845147aa"): "late",  # 25312
    ('Frostweb Spider', "132d059e2ee1b26f"): "defend",  # 25323
    ('Frostweb Spider', "4318a0f15d8c3067"): "defend",  # 25324
    ('Giant Shark', "08efafdf022a4283"): "attack",  # 26649
    ("Glissa's Retriever", "65055fee62f218aa"): "late",  # 27300
    ('Godsend', "1c599b4fa465d6f1"): "attack",  # 27846
    ('Goldmeadow Dodger', "cf2295f32fd0c848"): "late",  # 27946
    ('Gorgon Recluse', "62e0e40aa564cb9d"): "delayed",  # 28117
    ('Grasping Giant', "a5f2e12c001f5344"): "attack",  # 28340
    ('Grasping Giant', "2c2632a75430f98f"): "attack",  # 28343
    ('Grim Draugr', "5da9e5f60ba686f0"): "late",  # 28787
    ('Gutter Skulker // Gutter Shortcut', "766ec770f0b5c369"): "late",  # 29408
    ('Howlgeist', "842e9dabe9ba2900"): "late",  # 31666
    ('Ichor Synthesizer', "a78c51cbf29d3431"): "late",  # 32177
    ('Ichorclaw Myr', "8ebbc19baf72da33"): "attack",  # 32185
    ('Inferno Elemental', "95d5e94de948e6d0"): "attack",  # 32969
    ('Inferno Elemental', "ecf9059bc4c08a43"): "attack",  # 32970
    ('Infiltration Lens', "eee8a975b1912aff"): "attack",  # 33003
    ('Ironclaw Buzzardiers', "3c094d6929e974d8"): "late",  # 34447
    ('Jefferies Tube', "cfc74cc7d0e0e25a"): "late",  # 35100
    ('Jhessian Balmgiver', "c14d58d5686e10af"): "late",  # 35258
    ('Kaseto, Orochi Archmage', "b776d3160b036dd0"): "late",  # 36105
    ('Key to the City', "f5bc55d58dd0422f"): "late",  # 36618
    ('Key to the Side-Door', "a3a000b5998e4866"): "late",  # 36622
    ('Kolaghan Aspirant', "269eb8b1f052912b"): "attack",  # 37309
    ('Kolaghan Aspirant', "3bcfed9afe509496"): "attack",  # 37310
    ("Kozilek's Pathfinder", "bad07ccb12108b4f"): "late",  # 37479
    ('Kumena, Tyrant of Orazca', "ccef0c70824b3f79"): "late",  # 37729
    ('Lairwatch Giant', "9ad14b256b002b79"): "defend",  # 37909
    ("Lawmage's Binding", "41adf24307415b11"): "late",  # 38158
    ('Leaping Master', "ff39af09d7b2b8cc"): "late",  # 38259
    ('Loafing Giant', "b19ad5d8cd707c1d"): "defend",  # 39340
    ('Lochmere Serpent', "051c80f53abfaabd"): "late",  # 39388
    ('Loyal Sentry', "d6523033eab2be3a"): "defend",  # 39800
    ('Luminous Wake', "4d6d22294bf6286b"): "defend",  # 39932
    ('Luminous Wake', "feb8f1585ff08880"): "defend",  # 39933
    ('Meglonoth', "2d185880ed37c95a"): "defend",  # 41525
    ('Mindless Null', "7086bb42acc0cc9f"): "late",  # 42302
    ('Mirror Shield', "f4515c62bd1263d1"): "attack",  # 42601
    ('Mirror Shield', "80981afd149a20b4"): "attack",  # 42602
    ('Mirror Shield', "56b94c322ffd7d9f"): "attack",  # 42603
    ('Mounted Archers', "021d72f91278023d"): "defend",  # 43757
    ('Noble Stand', "4b8f9df66b81b960"): "defend",  # 45669
    ('Olog-hai Crusher', "0e3ef1f822f8395b"): "late",  # 46653
    ('Order // Chaos', "56e0ee3a266841e6"): "late",  # 47129
    ('Pia Nalaar', "3d7bd1dacbbd0d5f"): "late",  # 48984
    ('Plague Wight', "ea46764fdf16c4d1"): "attack",  # 49300
    ('Pride Guardian', "284bd1a7757ac17f"): "defend",  # 50008
    ('Rakdos Roustabout', "ea46764fdf16c4d1"): "attack",  # 51713
    ('Rashka the Slayer', "d99928dff1edc41f"): "defend",  # 52077
    ('Relic Golem', "d73c47517535e4a0"): "late",  # 53005
    ('Scrapdiver Serpent', "b02a613b42d620c8"): "late",  # 56814
    ('Serene Master', "39444f92846bd133"): "defend",  # 57740
    ('Shielded Aether Thief', "19b64303b1ce80ef"): "defend",  # 58479
    ('Simian Sling', "acc6cbcfda3dc4cb"): "attack",  # 59311
    ('Sinuous Vermin', "a62cc8ceaf6fe28a"): "late",  # 59417
    ('Slashing Tiger', "edb14ccee93b7480"): "attack",  # 59949
    ('Somberwald Alpha', "96bdfad7ca92dff0"): "attack",  # 60689
    ('Somberwald Vigilante', "d9e6764d97fb18c7"): "attack",  # 60695
    ('Sower of Chaos', "d0f39cec008489ad"): "late",  # 61130
    ('Summit Apes', "2db72fb6939e02a6"): "late",  # 63714
    ('Sustainer of the Realm', "760289bbf708f615"): "defend",  # 64453
    ('Temple Thief', "9575f52e29dfc542"): "late",  # 65807
    ('Tome Anima', "766ef189a1da296a"): "late",  # 69015
    ("Tormentor's Helm", "653e3830be567c2b"): "attack",  # 69205
    ('Training Drone', "aa414b24c04fc6db"): "late",  # 69383
    ('Trap Runner', "f2e690bc9738ac9a"): "added",  # 69511
    ('Untimely Malfunction', "9776e6ec821b84fd"): "late",  # 71642
    ('Vantress Gargoyle', "11978db4176f28ce"): "late",  # 72185
    ('Vicious Battlerager', "fac835ac552127ef"): "attack",  # 72930
    ('Whirler Rogue', "b35bb49017eb6056"): "late",  # 74930
    ('Wormwood Treefolk', "733b3dc667052242"): "late",  # 76012
    ('You Come to the Gnoll Camp', "8024dcf17952918e"): "late",  # 76490
}


def select(row, card):
    text = " ".join(row["comment"].split())
    return _CASES.get((row["card"], sha256(text.encode()).hexdigest()[:16]))
