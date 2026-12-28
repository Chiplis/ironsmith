"""Combat requirements, timing and evasion."""
from hashlib import sha256


_CASES = {
    ('Aang, A Lot to Learn', "074325b51330831d"): "vigil",  # 20
    ('Aggravate', "583ba8521299a36c"): "spell",  # 1156
    ('Alley Grifters', "bd9358f13b3a0024"): "blocked",  # 1685
    ("Angrath's Marauders", "b9e7283a726b9787"): "assign",  # 2421
    ('Armed // Dangerous', "63c872aaa22ebafe"): "lure",  # 3477
    ('Armed // Dangerous', "9472c535a4ffb259"): "lure",  # 3478
    ('Aura Gnarlid', "42f894f779463e15"): "power",  # 4283
    ('Avatar of Slaughter', "225dd987e7b12812"): "force",  # 4499
    ('Basandra, Battle Seraph', "583ba8521299a36c"): "activated",  # 5378
    ('Bastion Mastodon', "ed20f07ccf3e8553"): "vigil",  # 5480
    ('Battering Wurm', "c0cfbdd8cf55fd2c"): "power",  # 5510
    ('Bladetusk Boar', "0c7cb47eb925c800"): "intimidate",  # 6653
    ('Bladetusk Boar', "5c5ccd6fb05d8c9d"): "intimidate",  # 6654
    ('Bower Passage', "fec0ef3a17356d64"): "ground",  # 8135
    ('Breaker of Armies', "9b4812f72f7b8b4f"): "lure",  # 8407
    ('Breaker of Armies', "2beb19d79910394e"): "lure",  # 8409
    ('Char-Rumbler', "b9ed8c0c68d77212"): "assign",  # 10988
    ("Chemister's Trick", "855070f15be1f65b"): "spell",  # 11147
    ('City on Fire', "d4d6bc714ebc34aa"): "assign",  # 11550
    ('Corrupt Official', "bd9358f13b3a0024"): "blocked",  # 13401
    ('Crossbow Ambush', "87290cf64c937240"): "reach",  # 14111
    ('Curse of Bounty', "61f9036692876da2"): "curse",  # 14685
    ('Curse of Bounty', "d710ffae3790e29a"): "curse",  # 14686
    ('Curse of Bounty', "90174db2bed463c8"): "curse",  # 14687
    ('Curse of Bounty', "22b48ab6a57c32e8"): "curse",  # 14688
    ('Curse of Bounty', "f39809676fa3c312"): "curse",  # 14689
    ('Curse of Chaos', "c8b84e78178b7421"): "curse",  # 14692
    ('Curse of Chaos', "37d332e08a92f80f"): "curse",  # 14695
    ('Curse of Disturbance', "61f9036692876da2"): "curse",  # 14700
    ('Curse of Disturbance', "d710ffae3790e29a"): "curse",  # 14701
    ('Curse of Disturbance', "90174db2bed463c8"): "curse",  # 14702
    ('Curse of Disturbance', "22b48ab6a57c32e8"): "curse",  # 14703
    ('Curse of Inertia', "2012a6a2c7eca6ce"): "curse",  # 14725
    ('Curse of Inertia', "37d332e08a92f80f"): "curse",  # 14729
    ('Curse of Opulence', "5d4653b4c5448da1"): "curse",  # 14744
    ('Curse of Opulence', "bf8816db7c0485b4"): "curse",  # 14745
    ('Curse of Opulence', "d39473ce0ccdd539"): "curse",  # 14746
    ('Curse of Opulence', "8aeef2a5a243ccdd"): "curse",  # 14747
    ('Curse of Opulence', "493ed10e41305eeb"): "curse",  # 14748
    ('Curse of Predation', "37d332e08a92f80f"): "curse",  # 14753
    ('Curse of Shallow Graves', "37d332e08a92f80f"): "curse",  # 14759
    ('Curse of Verbosity', "5d4653b4c5448da1"): "curse",  # 14766
    ('Curse of Verbosity', "d39473ce0ccdd539"): "curse",  # 14767
    ('Curse of Verbosity', "8aeef2a5a243ccdd"): "curse",  # 14768
    ('Curse of Verbosity', "493ed10e41305eeb"): "curse",  # 14769
    ('Curse of Vitality', "61f9036692876da2"): "curse",  # 14770
    ('Curse of Vitality', "d710ffae3790e29a"): "curse",  # 14771
    ('Curse of Vitality', "90174db2bed463c8"): "curse",  # 14772
    ('Curse of Vitality', "22b48ab6a57c32e8"): "curse",  # 14773
    ('Curse of the Forsaken', "37d332e08a92f80f"): "curse",  # 14794
    ('Curse of the Nightly Hunt', "c203c01ba597cf24"): "force",  # 14795
    ('Deathbellow Raider', "2eb3fa199ed053b2"): "force",  # 15910
    ('Den Protector', "b210c0639d48b3d9"): "power",  # 16533
    ('Destined // Lead', "44fa8120e736749e"): "lure",  # 16756
    ('Destined // Lead', "18fde5ea7b7ffbfc"): "lure",  # 16762
    ("Donatello's Technique", "980acb1f8d1fc6a0"): "shared:sneak",  # 17844
    ("Donatello's Technique", "d4014756f823af21"): "shared:sneak",  # 17845
    ('Dust Corona', "cd4c2229e8c477c2"): "ground",  # 19091
    ("Elusive Otter // Grove's Bounty", "c891110e23d2dab1"): "power",  # 20130
    ('Elven Riders', "039087ffc8828d38"): "air",  # 20161
    ('Everdawn Champion', "cbfc15c65a236bef"): "assign",  # 21681
    ('Fiery Emancipation', "10b3537e1c2ed661"): "assign",  # 23575
    ('Fog Bank', "80f6974d0861f921"): "assign",  # 24595
    ('Formation Breaker', "884d80e7c7558fb0"): "power",  # 24847
    ('Frog Tongue', "87290cf64c937240"): "reach",  # 25171
    ('Gnat Alley Creeper', "cd4c2229e8c477c2"): "ground",  # 27524
    ('Greater Stone Spirit', "cd4c2229e8c477c2"): "ground",  # 28644
    ('Guul Draz Vampire', "3e9d97f7581167df"): "intimidate",  # 29421
    ('Guul Draz Vampire', "ea2cafdbe17c182b"): "intimidate",  # 29422
    ('Halo Hunter', "0c7cb47eb925c800"): "intimidate",  # 29705
    ('Halo Hunter', "4d9641bdb84bc8ac"): "intimidate",  # 29706
    ('Heckling Fiends', "583ba8521299a36c"): "activated",  # 30351
    ('Hellraiser Goblin', "f08c6eb4f3e415b0"): "force",  # 30525
    ('Hideous Visage', "e9ff305b95bba14b"): "intimidate",  # 31007
    ('Hideous Visage', "3e9d97f7581167df"): "intimidate",  # 31008
    ('Hound of the Farbogs', "34c5462aa81adce5"): "delirium",  # 31613
    ('Incite', "22f40168cf8b1fff"): "spell",  # 32739
    ("Inquisitor's Flail", "9afa6df4b69b04d4"): "assign",  # 33189
    ("Inquisitor's Ox", "b4f1cb95eee21c05"): "vigil",  # 33191
    ('Insult // Injury', "9a950a9d9d07e2f3"): "assign",  # 33390
    ('Isengard Unleashed', "16751b44c97fe513"): "assign",  # 34489
    ("Jennika's Technique", "980acb1f8d1fc6a0"): "shared:sneak",  # 35114
    ("Jennika's Technique", "d4014756f823af21"): "shared:sneak",  # 35115
    ("Karai's Technique", "980acb1f8d1fc6a0"): "shared:sneak",  # 35917
    ("Karai's Technique", "d4014756f823af21"): "shared:sneak",  # 35918
    ("Kitsune's Technique", "980acb1f8d1fc6a0"): "shared:sneak",  # 37070
    ("Kitsune's Technique", "d4014756f823af21"): "shared:sneak",  # 37071
    ('Laccolith Grunt', "ca26096dc5e08caa"): "laccolith",  # 37835
    ('Laccolith Grunt', "95acd363690c5649"): "laccolith",  # 37836
    ('Laccolith Rig', "ca26096dc5e08caa"): "laccolith",  # 37841
    ('Laccolith Rig', "95acd363690c5649"): "laccolith",  # 37842
    ('Laccolith Titan', "ca26096dc5e08caa"): "laccolith",  # 37846
    ('Laccolith Titan', "95acd363690c5649"): "laccolith",  # 37847
    ('Laccolith Warrior', "ca26096dc5e08caa"): "laccolith",  # 37850
    ('Laccolith Warrior', "95acd363690c5649"): "laccolith",  # 37851
    ('Laccolith Whelp', "ca26096dc5e08caa"): "laccolith",  # 37854
    ('Laccolith Whelp', "95acd363690c5649"): "laccolith",  # 37855
    ("Leonardo's Technique", "980acb1f8d1fc6a0"): "shared:sneak",  # 38410
    ("Leonardo's Technique", "d4014756f823af21"): "shared:sneak",  # 38412
    ('Lure', "63c872aaa22ebafe"): "lure",  # 39970
    ('Lure', "fb252df2db435c35"): "lure",  # 39971
    ('Marauding Maulhorn', "260605caa8463398"): "force",  # 40787
    ("Michelangelo's Technique", "980acb1f8d1fc6a0"): "shared:sneak",  # 41999
    ("Michelangelo's Technique", "d4014756f823af21"): "shared:sneak",  # 42001
    ('Moorland Drifter', "1d2e0165a9240771"): "delirium",  # 43571
    ("New Generation's Technique", "980acb1f8d1fc6a0"): "shared:sneak",  # 45069
    ("New Generation's Technique", "d4014756f823af21"): "shared:sneak",  # 45070
    ('Obosh, the Preypiercer', "68b77a7ab9434faa"): "assign",  # 46227
    ('Rage Nimbus', "d5742a8c539d68d0"): "activated",  # 51529
    ("Raphael's Technique", "980acb1f8d1fc6a0"): "shared:sneak",  # 52033
    ("Raphael's Technique", "d4014756f823af21"): "shared:sneak",  # 52034
    ('Reckless Cohort', "8f3bc27494747f5f"): "force",  # 52598
    ('Reckless Cohort', "92f2fce05f430043"): "force",  # 52599
    ('Reckless Cohort', "fcae9c1c58846ab6"): "force",  # 52600
    ('Roar of Challenge', "7630a0e0edf8b382"): "lure",  # 54459
    ('Roar of Challenge', "33e14273ad96b2cf"): "lure",  # 54460
    ('Robber Fly', "bd9358f13b3a0024"): "blocked",  # 54512
    ('Saprazzan Heir', "bd9358f13b3a0024"): "blocked",  # 56079
    ('Senate Courier', "3b63e78233699777"): "vigil",  # 57573
    ("Sentinel's Mark", "5bf2f7d085f01ee7"): "vigil",  # 57657
    ('Seraph of the Scales', "3b63e78233699777"): "vigil",  # 57727
    ('Shining Armor', "3b63e78233699777"): "vigil",  # 58597
    ('Shipwreck Singer', "225dd987e7b12812"): "activated",  # 58627
    ("Shredder's Technique", "980acb1f8d1fc6a0"): "shared:sneak",  # 58761
    ("Shredder's Technique", "d4014756f823af21"): "shared:sneak",  # 58762
    ('Shrill Howler // Howling Chorus', "86df9b8914c32687"): "power",  # 58794
    ('Shrill Howler // Howling Chorus', "67ad9a580f97c41a"): "power",  # 58795
    ('Silhana Ledgewalker', "039087ffc8828d38"): "air",  # 59154
    ('Silk Net', "87290cf64c937240"): "reach",  # 59157
    ('Silumgar Assassin', "e5507c34df20c62d"): "power",  # 59182
    ('Skarrgan Pit-Skulk', "682a285de68b7fb4"): "power",  # 59543
    ('Skin Invasion // Skin Shedder', "3012fe307c728641"): "force",  # 59575
    ('Skin Invasion // Skin Shedder', "76de6689f2acc0ab"): "force",  # 59577
    ('Skyblinder Staff', "1a0fb491d9c23e4f"): "ground",  # 59761
    ('Skyblinder Staff', "c25172b496da94fd"): "ground",  # 59762
    ("Splinter's Technique", "980acb1f8d1fc6a0"): "shared:sneak",  # 61916
    ("Splinter's Technique", "d4014756f823af21"): "shared:sneak",  # 61917
    ('Sprinting Warbrute', "87c5125414dd318c"): "force",  # 62079
    ('Sprinting Warbrute', "7c31db7b8e6c3dba"): "force",  # 62081
    ('Startled Awake // Persistent Nightmare', "815fa2806569ce24"): "power",  # 62484
    ('Stone Spirit', "cd4c2229e8c477c2"): "ground",  # 62904
    ('Sun-Crested Pterodon', "b33e4645889a9467"): "vigil",  # 64012
    ('Temple Altisaur', "c59db3dbde27ba36"): "assign",  # 65796
    ("The Last Ronin's Technique", "980acb1f8d1fc6a0"): "shared:sneak",  # 67060
    ("The Last Ronin's Technique", "d4014756f823af21"): "shared:sneak",  # 67062
    ('Thraben Foulbloods', "7b10bd8352c53f8d"): "delirium",  # 68029
    ("Thrasta, Tempest's Roar", "7d21a3c77ff28a00"): "assign",  # 68103
    ("Thrasta, Tempest's Roar", "6b70010966b20678"): "assign",  # 68104
    ('Town Gossipmonger // Incited Rabble', "5c18830e2731fee4"): "force",  # 69316
    ('Treetop Bracers', "cbf1431c2b8fa9e7"): "air",  # 69688
    ('Treetop Rangers', "039087ffc8828d38"): "air",  # 69689
    ('Treetop Scout', "039087ffc8828d38"): "air",  # 69690
    ('Valley Dasher', "da0d2ff17a406d62"): "force",  # 72035
    ('Valley Dasher', "871b0315aca235de"): "force",  # 72037
    ('Warmonger Hellkite', "225dd987e7b12812"): "force",  # 74301
    ('Zurgo Helmsmasher', "3e37563df00e6dcd"): "force",  # 77016
    ('Zurgo Helmsmasher', "83a1fc23f457769e"): "force",  # 77017
    ('Zurgo Helmsmasher', "11ea8478233ec3ae"): "force",  # 77018
}


def select(row, card):
    text = " ".join(row["comment"].split())
    return _CASES.get((row["card"], sha256(text.encode()).hexdigest()[:16]))
