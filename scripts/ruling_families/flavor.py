"""Exact token interactions involving named cards."""
from hashlib import sha256

CASES = {
    ("An Offer You Can't Refuse", "90bb4f90c2005aba"): "invalid",  # 2065
    ("Ancestors' Aid", "d2f3f0bac75a4c71"): "invalid",  # 2133
    ('Deadly Derision', "306b2cdcaecffa47"): "invalid",  # 15811
    ('Flick a Coin', "e7e73b09fdb64012"): "invalid",  # 24409
    ('Grim Bounty', "e879436cef2a43ad"): "invalid",  # 28781
    ("Hazel's Brewmaster", "1aecda94bccc25ae"): "invalid",  # 30135
    ('Late to Dinner', "b3ff8ce4034222d7"): "invalid",  # 38050
    ('Of Herbs and Stewed Rabbit', "996d228b511fd177"): "invalid",  # 46404
    ('Spider Food', "da66d370ddfa2f8c"): "invalid",  # 61543
    ("Vampire's Kiss", "c664067cbca35a21"): "invalid",  # 72098
    ('Volatile Fault', "2ec5d5513d52af80"): "invalid",  # 73673
    ('Volatile Fault', "7faaefe4a38c8afb"): "invalid",  # 73674
    ('Vraska, Relic Seeker', "0fbacf78601a2902"): "invalid",  # 73917
    ('Giant Opportunity', "58432c501f261791"): "food",  # 26638
    ('Giant Opportunity', "da86cde6118d4122"): "food",  # 26639
    ('Insatiable Appetite', "f1f7489042337c60"): "food",  # 33198
    ('Insatiable Appetite', "68147e84e3143c8f"): "food",  # 33199
    ("Pippin's Bravery", "c5b6e02689a219ea"): "food",  # 49150
    ("Pippin's Bravery", "83e9ec8c92e05af3"): "food",  # 49151
    ('Taste of Death', "4950226c340d0602"): "food",  # 65421
    ("Hobbit's Sting", "f73163454d0cd72b"): "food",  # 31230
    ('Gold Rush', "0fa4489c75783712"): "food",  # 27872
    ('Eastfarthing Farmer', "d0581d068fa66319"): "food",  # 19321
    ('Burdened Aerialist', "eee2f6f9a8077667"): "sac",  # 9024
    ('Captain Lannery Storm', "acc49bb482bf7640"): "sac",  # 9734
    ('Nuka-Cola Vending Machine', "4585b230feba9531"): "sac",  # 45874
    ('Nuka-Cola Vending Machine', "be7e5443aa7fd392"): "sac",  # 45875
    ('Rapacious Guest', "6420a0057957caa5"): "sac",  # 52024
    ("Sierra, Nuka's Biggest Fan", "8dc7276a39837998"): "sac",  # 59002
    ("Sierra, Nuka's Biggest Fan", "67d1a5b72ad22fb9"): "sac",  # 59003
    ('Ygra, Eater of All', "264d23a9e9bfe8fc"): "sac",  # 76418
    ('Sanguine Statuette', "914ac759cebcfc89"): "sac",  # 56045
    ('Sanguine Statuette', "4d9f00ec789ec62f"): "sac",  # 56046
    ('Briarbridge Patrol', "4693e564cf333cf7"): "sac",  # 8501
    ('Elanor Gardner', "ce07502afccbf839"): "sac",  # 19658
    ('Elanor Gardner', "2ecdddb3d5dee2f0"): "sac",  # 19659
    ('Butterbur, Bree Innkeeper', "306e10d8b261653e"): "check",  # 9165
    ('Butterbur, Bree Innkeeper', "aa4a059342b99aa0"): "check",  # 9166
    ('Nyla, Shirshu Sleuth', "c8756d8e77d95ce1"): "check",  # 45955
    ('Revel in Riches', "b485668602949935"): "check",  # 53664
    ('Voldaren Bloodcaster // Bloodbat Summoner', "a99cd6cc4daaf4ca"): "check",  # 73745
    ('Edward Kenway', "1c0b41418311fddd"): "check",  # 19522
    ('Honored Dreyleader', "a2be1bb7648b7726"): "entry",  # 31382
    ('Honored Dreyleader', "e639655b70c84ca1"): "entry",  # 31383
    ("Investigator's Journal", "c2ab299fe6e7b144"): "entry",  # 34288
    ('Odric, Blood-Cursed', "14a8a0ca78c15d8d"): "entry",  # 46391
    ('Misfortune Teller', "476e1868b1be1f89"): "entry",  # 42745
    ('Beza, the Bounding Spring', "64324d2690eea866"): "entry",  # 6219
    ('Beza, the Bounding Spring', "4312382e968608fe"): "entry",  # 6220
    ('Heartless Pillage', "dc3f7ee81b98279c"): "combat",  # 30276
    ('Heartless Pillage', "535a1a7038de4ec5"): "combat",  # 30277
    ('Malcolm, Keen-Eyed Navigator', "ee21b1fd2b0a2a01"): "combat",  # 40523
    ('Meriadoc Brandybuck', "677d71b6fdda4552"): "combat",  # 41807
    ('Ongoing Investigation', "ad3f304906eb40cb"): "combat",  # 46869
    ('Ragavan, Nimble Pilferer', "e7e88d10409c6edd"): "combat",  # 51522
    ('Shiny Impetus', "67561bcc2104459e"): "combat",  # 58601
    ('Thorough Investigation', "03183b78e8063d05"): "combat",  # 67937
    ('Bloodvial Purveyor', "ddf248327faf79df"): "combat",  # 7361
    ("Gourmand's Talent", "da5edd236e1e10b4"): "types",  # 28190
    ('Ragost, Deft Gastronaut', "1b0adcd21435a1a2"): "types",  # 51608
    ('Senator Peacock', "0823f9ffef523e77"): "types",  # 57575
    ('Dire Mimic', "0753c729f46997ab"): "types",  # 17184
    ('Goldhound', "bd9277c607a3a15a"): "types",  # 27931
    ('Embiggen', "5dbaffdc235f127f"): "types",  # 20282
    ('Tangletrove Kelp', "d77e56a846563bf3"): "types",  # 65332
    ('Tangletrove Kelp', "82689fe9187623b2"): "types",  # 65333
    ('Vihaan, Goldwaker', "a85f530604ef7b4d"): "types",  # 73017
    ('Vihaan, Goldwaker', "9c6e37f67169e59c"): "types",  # 73020
    ('Kitesail Larcenist', "2e1d385f413d0013"): "types",  # 37024
    ('Kitesail Larcenist', "a03ae753ac4e9d3c"): "types",  # 37025
    ('Kitesail Larcenist', "a77adb22f0fe8892"): "types",  # 37026
    ("Vraska, Betrayal's Sting", "8807c7ed0b3a4c8a"): "types",  # 73912
    ('Minimus Containment', "9b6fbfb918ac86da"): "types",  # 42399
    ('Sugar Coat', "6401feeac672fbb2"): "types",  # 63652
    ('Fake Your Own Death', "2ac1acdc454fc4f0"): "death",  # 22531
    ('Fake Your Own Death', "08cb496dc9aa409a"): "death",  # 22532
    ('Hullbreacher', "eec04cf5f0d29067"): "death",  # 31738
    ('Quark, Humble Proprietor', "c91f2cfdf191a124"): "death",  # 51159
    ('Quark, Humble Proprietor', "a5812e5fc7c31a4d"): "death",  # 51160
}


def select(row, card):
    digest = sha256(row["comment"].encode()).hexdigest()[:16]
    return CASES.get((row["card"], digest))
