"""Named damage effects and exact ruling clauses."""
from hashlib import sha256

CASES = {
    ('Aether Revolt', "f42feadde1d59a97"): "energy",  # 828
    ('Aether Revolt', "74c1ba64fc954d98"): "energy",  # 832
    ('Aether Revolt', "e8819ef1d56688d6"): "energy",  # 834
    ('Aether Revolt', "d0734b5a708ac84f"): "amplify",  # 830
    ('Aether Revolt', "d4a8b32bc5bf259f"): "amplify",  # 831
    ('Aether Revolt', "a93d934249cc4f72"): "amplify",  # 838
    ('Curse of Bloodletting', "3a4c9fc76e8dd4df"): "amplify",  # 14681
    ('Curse of Bloodletting', "1680d7619ab234c9"): "amplify",  # 14682
    ('Curse of Bloodletting', "118ad50bee082f34"): "amplify",  # 14683
    ('Curse of Bloodletting', "24300ed985aa30fd"): "amplify",  # 14684
    ('Embermaw Hellion', "59387e1ea811dbff"): "amplify",  # 20270
    ('Embermaw Hellion', "3188368dfb7a45fe"): "amplify",  # 20271
    ('Embermaw Hellion', "6fdabb434aeb8a29"): "amplify",  # 20272
    ('Fated Firepower', "fa975d10e46890b0"): "amplify",  # 22899
    ('Fated Firepower', "5ce862e1fc354ec1"): "amplify",  # 22900
    ('Fated Firepower', "f0daf16a01cb52a3"): "amplify",  # 22901
    ('Ojer Axonil, Deepest Might // Temple of Power', "f4b4552368839e28"): "amplify",  # 46475
    ('Ojer Axonil, Deepest Might // Temple of Power', "5279a0bb6340ece9"): "amplify",  # 46478
    ('Ojer Axonil, Deepest Might // Temple of Power', "1acc2e0abe232230"): "amplify",  # 46479
    ('Spiked Corridor // Torture Pit', "7d952812cc1b07c0"): "amplify",  # 61611
    ('Spiked Corridor // Torture Pit', "affa51340b48a5e2"): "amplify",  # 61613
    ('Spiked Corridor // Torture Pit', "4b72dddbd0306e41"): "amplify",  # 61618
    ('Taii Wakeen, Perfect Shot', "389bc3c6af681acc"): "amplify",  # 65059
    ('Taii Wakeen, Perfect Shot', "a7ffd2a56d4b3ba9"): "amplify",  # 65061
    ('The Rollercrusher Ride', "cf93f8c08671d5ca"): "amplify",  # 67423
    ('The Rollercrusher Ride', "ddf0b96adf1f6695"): "amplify",  # 67424
    ('The Rollercrusher Ride', "a6448bd16ca59bc1"): "amplify",  # 67425
    ("Chandra's Pyreling", "95c2dbbac09dd590"): "count",  # 10767
    ("Chandra's Spitfire", "639d5fba9a30181a"): "count",  # 10777
    ("Chandra's Spitfire", "f7c6cd963b20d608"): "count",  # 10778
    ('Fear of Burning Alive', "08779c85fa715a3d"): "count",  # 23056
    ('Fear of Burning Alive', "e796102b8afce641"): "count",  # 23057
    ('Fear of Burning Alive', "5d9c7113d099fbb9"): "count",  # 23058
    ('Taii Wakeen, Perfect Shot', "b161fcf86a1dbf89"): "count",  # 65060
    ('Virtue of Courage // Embereth Blaze', "08779c85fa715a3d"): "count",  # 73174
    ('Wildfire Elemental', "97fafa75a364424f"): "count",  # 75244
    ('Wildfire Elemental', "6471f177a275e26c"): "count",  # 75245
    ('Blessed Sanctuary', "9fbb1622f36b8c27"): "block",  # 6812
    ('Crystal Barricade', "f83b36f134b69021"): "block",  # 14394
    ('Magebane Armor', "9673a49c98dd08a6"): "block",  # 40245
    ('Mark of Asylum', "9c1ee434ca0cae6a"): "block",  # 40965
    ("Tajic, Legion's Edge", "5f752c5caf26c2e4"): "block",  # 65111
    ('The Wanderer', "12008c1906497807"): "block",  # 67606
    ("Archaic's Agony", "118adb508460b1f9"): "excess",  # 3074
    ("Archaic's Agony", "5ef620cc32dac8c1"): "excess",  # 3078
    ('Bolg of the North', "118adb508460b1f9"): "excess",  # 7636
    ('Cramped Vents // Access Maze', "118adb508460b1f9"): "excess",  # 13880
    ('Cramped Vents // Access Maze', "83b0c7e58e6bc26c"): "excess",  # 13885
    ("Nahiri's Warcrafting", "7ebfeed8dfd04871"): "excess",  # 44388
    ("Nahiri's Warcrafting", "99653f6e89e5ecc8"): "excess",  # 44389
    ('Overclocked Electromancer', "118adb508460b1f9"): "excess",  # 47507
    ('Ravenous Tyrannosaurus', "cb333ad5735ef9f7"): "excess",  # 52262
    ("Toralf, God of Fury // Toralf's Hammer", "3297f4429463301b"): "excess",  # 69146
    ('Violent Echoes', "118adb508460b1f9"): "excess",  # 73122
    ('Violent Echoes', "bfc411ac2a15f2b8"): "excess",  # 73123
    ('Barbed Bloodletter', "0f3489932414f3d4"): "wither",  # 5214
    ('Massacre Girl, Known Killer', "f0f93b7bf146bbea"): "wither",  # 41181
    ('Soul-Scar Mage', "aae58eef2519f626"): "wither",  # 61004
    ('Soul-Scar Mage', "2a542f48a2a2d4a9"): "wither",  # 61006
    ('Soul-Scar Mage', "3d1cd644cb3b68d8"): "wither",  # 61007
    ('Spinerock Tyrant', "7fc88848e863699a"): "wither",  # 61677
    ('Village Pillagers', "db00bbc491553ea8"): "wither",  # 73044
    ('Bloodcrazed Goblin', "84b65a1253d28798"): "goblin",  # 7210
    ('Bloodcrazed Goblin', "9431ed3b5fa9b3cb"): "goblin",  # 7211
    ('Bloodcrazed Goblin', "7cccd42fdbf0ff1f"): "goblin",  # 7212
    ('Bloodcrazed Goblin', "4884c755fe826005"): "goblin",  # 7213
    ('Bloodcrazed Goblin', "ec20b28a6801081f"): "goblin",  # 7214
    ('Indulge // Excess', "df2b7d55d81d6d7a"): "other",  # 32883
    ('Spiteful Sliver', "ddaff628fa4f5a63"): "other",  # 61844
    ('Spiteful Sliver', "00508ae693e2376f"): "other",  # 61845
    ('Spiteful Sliver', "f82d482d705c51f2"): "other",  # 61846
    ('The Fallen', "a9517cf8afe85844"): "other",  # 66883
    ('The Fallen', "6558580bca059459"): "other",  # 66884
    ('The Fallen', "70e5674c0f292eff"): "other",  # 66885
    ('The Fallen', "a824da31657e7606"): "other",  # 66886
    ('Wicked Guardian', "ae93b86245597273"): "other",  # 75067
    ('Wicked Guardian', "0b51f0fd85c83e68"): "other",  # 75068
    ('Wicked Guardian', "9f165b859c33075a"): "other",  # 75070
}


def select(row, card):
    digest = sha256(row["comment"].encode()).hexdigest()[:16]
    return CASES.get((row["card"], digest))
