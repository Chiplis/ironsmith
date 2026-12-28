"""Multiplayer selection, simultaneous sacrifice and trigger order."""
from hashlib import sha256

CASES = {
    ('Abyssal Gatekeeper', "61cafd55c7e6c035"): "all",  # 270
    ('Anowon, the Ruin Sage', "323f8a0fa63d4353"): "all",  # 2579
    ('Barter in Blood', "e284f82469949cb1"): "all",  # 5364
    ('Benalish Sleeper', "f45dd70dee98a068"): "all",  # 6034
    ('Blasphemous Edict', "4e8c15194fd7cef0"): "all",  # 6676
    ('By Invitation Only', "4e8c15194fd7cef0"): "all",  # 9177
    ('Covetous Elegy', "b0b01769f72bb1fd"): "all",  # 13753
    ('Merchant of Venom', "fa926122e254575a"): "all",  # 41691
    ('Deadly Brew', "3ddbd818a1b2da60"): "all",  # 15799
    ("Demon's Disciple", "f07725eb0e55a2af"): "all",  # 16462
    ('Destined Confrontation', "0cac65d66781e0bb"): "all",  # 16766
    ('Destructive Force', "b33e0dc11106a0dc"): "all",  # 16776
    ('Ember Swallower', "dd31a9f04e8853de"): "all",  # 20232
    ('Fleshbag Marauder', "eb0778989a07a292"): "all",  # 24397
    ('Liliana, Dreadhorde General', "9b4f06a5c2afd5c5"): "all",  # 38998
    ('Lokhust Heavy Destroyer', "a8f564cc107e43ef"): "all",  # 39442
    ('Necrotic Hex', "2536cf1c7b065879"): "all",  # 44774
    ("Rankle's Prank", "11a4aeabff2e53b9"): "all",  # 52001
    ('Reign of the Pit', "36f7e600a08fa4e4"): "all",  # 52912
    ('Rise of the Witch-king', "b9cad68aaff4d5c3"): "all",  # 54202
    ('Season of Loss', "da2fb71eb545a6e4"): "all",  # 57161
    ('Single Combat', "35d7e7d7830c5c26"): "all",  # 59374
    ('Slaughter the Strong', "2b331e922847ea61"): "all",  # 59963
    ('Slum Reaper', "64bb704e7dd01e7a"): "all",  # 60191
    ('Social Snub', "519b3bf8b6643c32"): "all",  # 60536
    ('Taste of Death', "d23016034e2d9450"): "all",  # 65419
    ("Tergrid's Shadow", "d19248520e77c31c"): "all",  # 66033
    ('Zodiark, Umbral God', "41cb1af55e448be2"): "all",  # 76897
    ('Baleful Beholder', "dc057194ce5b9b97"): "enemy",  # 4979
    ('Butcher of Malakir', "5c646ed8e7c635e6"): "enemy",  # 9162
    ('Chittering Harvester', "2b9855407d155aa9"): "enemy",  # 11262
    ('Crackling Doom', "cd151c0598b7b8ca"): "enemy",  # 13808
    ('Dictate of Erebos', "5c646ed8e7c635e6"): "enemy",  # 16979
    ('Dusk Mangler', "82b8f2d170f56bce"): "enemy",  # 19039
    ('Eradicator Valkyrie', "3cc92d6c082ff07c"): "enemy",  # 21132
    ('Extract a Confession', "af59e71342aae2ce"): "enemy",  # 22200
    ('Flare of Malice', "8f13120c97c1118e"): "enemy",  # 24244
    ('Goremand', "c87dbd44a7f9efa3"): "enemy",  # 28114
    ('Grave Pact', "9ce533de4845f774"): "enemy",  # 28390
    ('Mire in Misery', "996ef6dfb4df0cd9"): "enemy",  # 42472
    ('Papalymo Totolymo', "43fdacbeaf68a292"): "enemy",  # 47910
    ('Professor Onyx', "ddf654c35ea22145"): "enemy",  # 50353
    ('Rampage of the Valkyries', "13e48ca6e0043c84"): "enemy",  # 51879
    ('Shadowgrange Archfiend', "13af958da8d2c694"): "enemy",  # 58046
    ('Sheoldred // The True Scriptures', "0fe5489d2fd72faa"): "enemy",  # 58403
    ('Silverclad Ferocidons', "222f202a9fc9a082"): "enemy",  # 59244
    ('Soul Shatter', "76c1355068c1603a"): "enemy",  # 60937
    ('The Eldest Reborn', "2af0aadae8f2441a"): "enemy",  # 66796
    ("Vona's Hunger", "b6dc057ba2194f74"): "enemy",  # 73842
    ('Witch of the Moors', "19c4100d4af0a634"): "enemy",  # 75619
    ('Yawning Fissure', "4b2882b8c29f6c58"): "enemy",  # 76393
    ('Butcher of Malakir', "6756c9d48c1ebb0d"): "chain",  # 9160
    ('Butcher of Malakir', "db8a6b7944c8bc63"): "chain",  # 9161
    ('Dictate of Erebos', "8028cf11c06582ef"): "chain",  # 16976
    ('Dictate of Erebos', "982fb7403571dd7a"): "chain",  # 16977
    ('Grave Pact', "ef64acff61a205f8"): "chain",  # 28386
    ("Liliana's Triumph", "e8ebed4bfad0f88a"): "dark",  # 38993
    ('Plaguecrafter', "f21ba2e49aecf512"): "dark",  # 49308
    ('Plaguecrafter', "a07a6d9158265fc1"): "dark",  # 49309
    ('Dark Intimations', "88a3388f6a209c1e"): "dark",  # 15360
    ('Dark Intimations', "9697146b20417e0d"): "dark",  # 15361
    ('Dark Intimations', "2b33aca4a2342b01"): "dark",  # 15364
    ('Dark Intimations', "5d008fd34d014f41"): "dark",  # 15365
    ('It That Betrays', "d97e3181340eb7f5"): "betray",  # 34561
    ('It That Betrays', "3aac9b903e69a08b"): "betray",  # 34562
    ('It That Betrays', "c5b9fa9247c33559"): "betray",  # 34563
    ('It That Betrays', "e1dfdff7788bf4b3"): "betray",  # 34564
    ('It That Betrays', "59404385fad7ce46"): "betray",  # 34565
    ("Gideon's Triumph", "c3fbebad856daf40"): "gideon",  # 26739
    ("Gideon's Triumph", "1cc7770d579bfda7"): "gideon",  # 26740
    ("Gideon's Triumph", "728794d130e83b27"): "gideon",  # 26741
    ("Gideon's Triumph", "b6483f20e995f209"): "gideon",  # 26742
    ("Gideon's Triumph", "957520ee66729a7f"): "gideon",  # 26743
    ("Gideon's Triumph", "b4b006ea15a278d9"): "gideon",  # 26744
    ("Gideon's Triumph", "5637f484692aa426"): "gideon",  # 26745
    ('Cataclysm', "fef4a77de226ea7c"): "save",  # 10155
    ('Cataclysmic Gearhulk', "d2d33459162deb8f"): "save",  # 10160
    ('Mythos of Snapdax', "f1ebc728a4bb179b"): "save",  # 44284
    ('Mythos of Snapdax', "25e9516e8cf8438a"): "save",  # 44287
    ('Mythos of Snapdax', "6044396599c4b237"): "save",  # 44288
    ('Mythos of Snapdax', "86a86a5f636b1d7b"): "save",  # 44289
    ("Razia's Purification", "2f348dae9a40b995"): "save",  # 52318
}


def select(row, card):
    digest = sha256(row["comment"].encode()).hexdigest()[:16]
    return CASES.get((row["card"], digest))
