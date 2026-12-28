"""Life changes, losing conditions and their replacements."""
from hashlib import sha256

# Pin each named card to the full ruling text.
CASES = {
    ('Lich', "0f810accda8133df"): "lich",  # 38628
    ('Lich', "8479f5fdc7521992"): "lich",  # 38629
    ('Lich', "0caa27b80596861e"): "lich",  # 38630
    ('Lich', "5a6fbfa7f95a9dcb"): "lich",  # 38631
    ('Lich', "38646d27cf74cf8d"): "lich",  # 38632
    ('Lich', "1267c213e80b3c08"): "lich",  # 38634
    ('Lich', "80e9122f4529707a"): "lich",  # 38635
    ('Lich', "28adea0c29f8032f"): "lich",  # 38636
    ("Lich's Mastery", "7cfc2c78fead3529"): "mastery",  # 38639
    ("Lich's Mastery", "804e49a66ac9cfd0"): "mastery",  # 38640
    ("Lich's Mastery", "10201b8c567dbbe2"): "mastery",  # 38643
    ('Nefarious Lich', "f0547c128610a859"): "nefarious",  # 44824
    ('Nefarious Lich', "0a499c8aa4d7c27b"): "nefarious",  # 44825
    ('Firesong and Sunspeaker', "fc683230b7897832"): "firesong",  # 23993
    ('Firesong and Sunspeaker', "21fbdf9d154ed10a"): "firesong",  # 23994
    ('Firesong and Sunspeaker', "7aaf4b68aa5ef254"): "firesong",  # 23996
    ('Firesong and Sunspeaker', "9aac4703caec4b8a"): "firesong",  # 23997
    ('Firesong and Sunspeaker', "3784b4d252413fd9"): "firesong",  # 23998
    ('Firesong and Sunspeaker', "8703eef592ee3402"): "firesong",  # 23999
    ('Stunning Reversal', "4c99eb08a0d5bf40"): "reversal",  # 63518
    ('Stunning Reversal', "cb41d2fc2cd5eb40"): "reversal",  # 63519
    ('Stunning Reversal', "ceef1a8e6454b64b"): "reversal",  # 63520
    ('Stunning Reversal', "cc01a29bf63256b3"): "reversal",  # 63521
    ('Stunning Reversal', "701ec2a98bd0b29f"): "reversal",  # 63522
    ('Stunning Reversal', "8bffe6fbb7fb6e16"): "reversal",  # 63523
    ('Stunning Reversal', "f0797d41adc80639"): "reversal",  # 63524
    ('Stunning Reversal', "4770004ed242fe90"): "reversal",  # 63526
    ('Enduring Angel // Angelic Enforcer', "50b1d4033fd64b9f"): "destiny",  # 20759
    ('Enduring Angel // Angelic Enforcer', "1f0523afeff1229e"): "destiny",  # 20760
    ('Angel of Grace', "991e47ad6eceeb19"): "floor",  # 2272
    ('Angel of Grace', "80ad5b52617f1cec"): "floor",  # 2273
    ('Angel of Grace', "ae0dc27fce43f3d3"): "floor",  # 2276
    ('Angel of Grace', "abf41e9f7b7d2635"): "floor",  # 2277
    ('Serra the Benevolent', "5ecd0c982da37527"): "floor",  # 57796
    ('Serra the Benevolent', "92235077f1abb105"): "floor",  # 57797
    ('Serra the Benevolent', "f2a95e5718f5355f"): "floor",  # 57799
    ('Serra the Benevolent', "4db506b95d45b824"): "floor",  # 57800
    ('Sustaining Spirit', "859122c5a85017d9"): "floor",  # 64454
    ('Sustaining Spirit', "1c32cadd3232a453"): "floor",  # 64457
    ('Sustaining Spirit', "c474e5368e288478"): "floor",  # 64458
    ('Biorhythm', "30a7dd385b97b7aa"): "counts",  # 6382
    ('Biorhythm', "24fc79e2ca3f7f7e"): "counts",  # 6383
    ('Shaman of Forgotten Ways', "9f6375694921c566"): "counts",  # 58124
    ('Shaman of Forgotten Ways', "ddf8fb3f458d9ada"): "counts",  # 58125
    ('Shaman of Forgotten Ways', "da19dfed7d05ff97"): "counts",  # 58126
    ('Arbiter of Knollridge', "99e7e4a98443584c"): "equal",  # 2861
    ('Repay in Kind', "cf48bf6b89206c83"): "equal",  # 53188
    ('Beacon of Immortality', "835f2c94fd026142"): "beacon",  # 5696
    ('Beacon of Immortality', "45a3535988413af3"): "beacon",  # 5697
    ('Children of Korlis', "c57784b1e01d9174"): "children",  # 11192
    ('Children of Korlis', "47b0af5d6757149d"): "children",  # 11193
    ('Tainted Remedy', "8283a09af1cbb7f4"): "remedy",  # 65090
    ('Worldfire', "faba90245c08d077"): "worldfire",  # 75969
    ('Worldfire', "d1c2761b615ecbdc"): "worldfire",  # 75970
    ('Worldfire', "75cba0bec26dafe5"): "worldfire",  # 75971
    ('Reanimate', "b0525c0113fb904a"): "reanimate",  # 52466
    ('Reanimate', "e79a37e18adedc45"): "reanimate",  # 52469
    ('Triskaidekaphobia', "715a1e177d3bb2ec"): "triska",  # 69813
    ('Triskaidekaphobia', "410a62bf273aa38f"): "triska",  # 69814
    ('Triskaidekaphobia', "cb348bd9a96a513c"): "triska",  # 69816
    ('Ludevic, Necro-Alchemist', "a719a6292c11910e"): "lurking",  # 39837
    ('Ludevic, Necro-Alchemist', "70a1bfb5280184dc"): "lurking",  # 39838
    ('Ludevic, Necro-Alchemist', "24d94fafc1a78dd8"): "lurking",  # 39842
    ('Ludevic, Necro-Alchemist', "3bdf967330ff76cb"): "lurking",  # 39843
    ('Ludevic, Necro-Alchemist', "765eeff0b68da83f"): "lurking",  # 39846
    ('Sygg, River Cutthroat', "71e493b25ad61af4"): "lurking",  # 64753
    ('Sygg, River Cutthroat', "3cb17dd8714d4ddc"): "lurking",  # 64754
    ('Sygg, River Cutthroat', "10a46d9a73bfd50a"): "lurking",  # 64755
    ('Sygg, River Cutthroat', "a0541fcedcc9b564"): "lurking",  # 64756
    ('Sygg, River Cutthroat', "a01c16979e14c78d"): "lurking",  # 64757
    ('Sygg, River Cutthroat', "5b1b26c9fe079b8c"): "lurking",  # 64758
    ('Regal Bloodlord', "1981c4cdefad2442"): "angels",  # 52857
    ('Regal Bloodlord', "ecd3413e99782f8b"): "angels",  # 52859
    ('Regal Bloodlord', "1f948e040f0d0984"): "angels",  # 52860
    ('Regna, the Redeemer', "bcab6c26b8c803fd"): "angels",  # 52888
    ('Regna, the Redeemer', "a9bb71c07cbcef46"): "angels",  # 52891
    ('Regna, the Redeemer', "ad64697a82c8df01"): "angels",  # 52892
    ('Resplendent Angel', "48042fe53f3fb49c"): "angels",  # 53398
    ('Resplendent Angel', "86bb7bb335f40670"): "angels",  # 53400
    ('Resplendent Angel', "1224cdf075ab0f5c"): "angels",  # 53401
    ('Resplendent Angel', "9905719ae9f8d04c"): "angels",  # 53402
    ('Archfiend of Despair', "2f55ca88a6fcd498"): "despair",  # 3142
    ('Archfiend of Despair', "f22052fd492fb033"): "despair",  # 3144
    ('Blood Tyrant', "4706838d412d8015"): "tyrant",  # 7118
    ('Screaming Nemesis', "7da32d677de43fb6"): "scars",  # 56853
    ('Screaming Nemesis', "ae378669d1af7714"): "scars",  # 56854
    ('Screaming Nemesis', "1e68c47086174c8b"): "scars",  # 56855
    ('Screaming Nemesis', "7ee4c38d7bb79990"): "scars",  # 56856
    ('Screaming Nemesis', "35445e37a9dd91e1"): "scars",  # 56857
    ('Stigma Lasher', "24a90d7d9bc13667"): "scars",  # 62719
    ('Stigma Lasher', "9665b121f3802efd"): "scars",  # 62720
    ('Blood Researcher', "e31e12477c226f08"): "lethal",  # 7094
    ('Vampire Scrivener', "33895fda435ffbcb"): "lethal",  # 72083
    ('Vampire Scrivener', "475d8309f5291dcb"): "watch",  # 72086
    ('Vengeful Warchief', "5e22c6eeec658f51"): "watch",  # 72586
    ('Vengeful Warchief', "5d1bb549678e187c"): "watch",  # 72587
    ('Vengeful Warchief', "aeefa46aefb4590f"): "watch",  # 72589
    ('Personal Incarnation', "b199bcd7444a14b5"): "half",  # 48543
    ('Personal Incarnation', "4d294e33daf04836"): "half",  # 48544
    ('Personal Incarnation', "463dd01b17c469d7"): "half",  # 48545
    ('Quietus Spike', "86a59f00937b2ffa"): "half",  # 51329
    ('Virtus the Veiled', "593c5461e7f33251"): "half",  # 73265
    ('Cloudsteel Kirin', "27cf7e0d29136339"): "cloud",  # 12022
}


def select(row, card):
    digest = sha256(row["comment"].encode()).hexdigest()[:16]
    return CASES.get((row["card"], digest))
