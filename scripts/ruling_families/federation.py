"""Borg, federation, changeling, and shared Sliver abilities."""
import re

GROUPS = {
    "assimilate": (3992, 4000, 7946, 7949, 15853, 26787, 66559, 66560, 66561, 66600),
    "federation": (9727, 31557, 33023, 35071, 55434, 56111, 56112, 62371),
    "change": (252, 253, 254, 255, 14024, 14034, 23783, 24853, 41138, 41142, 41143, 42534, 44461, 44462, 44465, 48548, 48552, 62237, 62240, 66543, 66553),
    "layers": (2003, 14698, 27555, 27558, 27561, 60406, 76443),
    "constrict": (12949, 12950, 12951, 12956, 12957, 12958, 12959, 12960),
    "legend": (60150, 60152, 60154),
    "arrival": (17954, 17955, 29903, 29904, 41858),
    "sliver": (14463, 15417, 18561, 31189, 31190, 31195, 40069, 41891, 42900, 49291, 51280, 51282, 54815, 54817, 60144, 60155, 60163, 41303),
}


def select(row, card):
    for key, ids in GROUPS.items():
        if row["id"] in ids and re.search(r"borg|assimilate|sliver|changeling|shapeshifter|goat|creature type|Maturation Chamber|Hivestone|Curse of Conformity|Snakeform", row["card"]+" "+row["comment"], re.I):
            return key
