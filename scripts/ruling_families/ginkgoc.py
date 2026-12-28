"""Furygale through Geistflame, guarded by card and ruling text."""
from hashlib import sha256

CASES = {
    ('Flickerform', "698cf8f0965bd385"): "copy_aura",  # 24418
    ('Flickering Spirit', "aa1d399028f8962f"): "owner",  # 24420
    ('Fork', "4fa008c4f87eaab6"): "fork",  # 24815
    ('Foul Emissary', "ed4b382f3cf1f101"): "emerge",  # 24958
    ('Furygale Flocking', "c7dd8bf3f3932e65"): "flocking",  # 25503
    ('Furygale Flocking', "92615473ee207b0d"): "flocking",  # 25504
    ('Furygale Flocking', "5a3237836945a864"): "flocking",  # 25505
    ('Fynn, the Fangbearer', "bcc16c2f97655b2a"): "poison",  # 25526
    ("G'raha Tia, Scion Reborn", "1c6795b89e45468c"): "gates",  # 25534
    ('Gabriel Angelfire', "a5a0aee570e5956b"): "gabriel",  # 25537
    ('Gadwick, the Wizened', "32303c9d8cfc56f8"): "gadwick",  # 25577
    ("Gaea's Avenger", "ef9ab64168d231c4"): "avenger",  # 25578
    ("Gaea's Blessing", "568cb6f35df413e7"): "blessing",  # 25581
    ("Gaea's Revenge", "84acba383a1a3a87"): "revenge",  # 25596
    ("Gaea's Revenge", "94bbb8e135efd8a5"): "revenge",  # 25597
    ('Galadhrim Ambush', "b7a13b57ca8a08bf"): "ambush",  # 25621
    ("Gale's Redirection", "2f6ceb2c4b63af37"): "redirection",  # 25665
    ("Gale's Redirection", "95c1c32febdc18ba"): "redirection",  # 25666
    ('Gallia of the Endless Dance', "67c28db5751833b4"): "gallia",  # 25704
    ('Gallia of the Endless Dance', "43d2cfcf243884e5"): "gallia",  # 25705
    ('Gallia of the Endless Dance', "7a79077b006d7cb9"): "gallia",  # 25706
    ('Galloping Lizrog', "135f0eee62730ec4"): "lizrog",  # 25717
    ('Galloping Lizrog', "5461b0012c5818c1"): "lizrog",  # 25718
    ('Galloping Lizrog', "ad89ad1d10d3973a"): "lizrog",  # 25719
    ("Galuf's Final Act", "981bac53183d0fce"): "galuf",  # 25723
    ('Galvanic Bombardment', "1caa5eb7fe94e356"): "bombardment",  # 25724
    ('Game of Chaos', "278c051ce09f4d0b"): "chaos",  # 25784
    ('Gandalf of the Secret Fire', "348809e1c11290a5"): "suspend",  # 25796
    ('Gandalf the White', "cd65bf08e6ab0bb3"): "gandalf",  # 25819
    ("Gandalf's Sanction", "d961884f6f3ee8c0"): "gandalf",  # 25827
    ("Gandalf, Goblins' Bane // Flameshape", "b0cd96c8c9c4d8ab"): "gandalf",  # 25841
    ('Gang of Elk', "2fc23a267c12b8fe"): "elk",  # 25872
    ('Gangrenous Zombies', "8a38018d1042261e"): "snow",  # 25878
    ('Gardenize', "06eea1f1e181d2c7"): "garden",  # 25881
    ('Gargantuan Gorilla', "4920b067e69efafc"): "gorilla",  # 25913
    ('Garland, Royal Kidnapper', "9dcb4151d68c00db"): "garland",  # 25931
    ('Garland, Royal Kidnapper', "207ac46dec59ccdd"): "garland",  # 25938
    ('Garnet, Princess of Alexandria', "c61f40f448c9289a"): "garnet",  # 25941
    ('Garruk Relentless // Garruk, the Veil-Cursed', "b25dac7bcc4b0880"): "relentless",  # 25943
    ('Garruk Relentless // Garruk, the Veil-Cursed', "76112b5071f29e8b"): "relentless",  # 25944
    ('Garruk Relentless // Garruk, the Veil-Cursed', "c7560332162fe61e"): "relentless",  # 25945
    ('Garruk Relentless // Garruk, the Veil-Cursed', "411eec37dc0b2e5f"): "relentless",  # 25946
    ('Garruk Wildspeaker', "dbaf1b6ba2e712cb"): "wildspeaker",  # 25949
    ("Garruk's Harbinger", "b2ae60be202e5088"): "harbinger",  # 25952
    ('Garruk, Apex Predator', "538b411e9d15f69e"): "apex",  # 25968
    ('Garruk, Apex Predator', "2e06b134d301731c"): "apex",  # 25969
    ('Garruk, Caller of Beasts', "62de0bba9d8c4ae8"): "caller",  # 25970
    ('Garruk, Caller of Beasts', "07b9ee9bbe1feda5"): "caller",  # 25971
    ('Garruk, Cursed Huntsman', "5cd75ad5c6cfc883"): "huntsman",  # 25972
    ('Garruk, Primal Hunter', "45ef0146a1432ad7"): "primal",  # 25975
    ('Garruk, Savage Herald', "9cc443d2857e0366"): "herald",  # 25977
    ('Garruk, Savage Herald', "3fb4142d661e20f8"): "herald",  # 25979
    ('Gaseous Form', "f9de01f9d5214ae0"): "gaseous",  # 26005
    ('Gau, Feral Youth', "9efc15ae1beb559d"): "gau",  # 26065
    ('Gavi, Nest Warden', "71e05660874013f5"): "gavi",  # 26072
    ('Gavi, Nest Warden', "c8eedf85c37313f9"): "gavi",  # 26073
    ("Geistcatcher's Rig", "835aa89765be6819"): "rig",  # 26122
    ('Geistflame Reservoir', "29bc2bc16b642401"): "reservoir",  # 26129
}


def select(row, card):
    digest = sha256(row["comment"].encode()).hexdigest()[:16]
    return CASES.get((row["card"], digest))
