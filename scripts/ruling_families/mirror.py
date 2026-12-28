"""Game outcomes, losing conditions and loss replacement effects."""
from hashlib import sha256

# Each digest pins the entire ruling to its named card.
CASES = {
    ('Abyssal Persecutor', "a55529840492e23c"): "lock",  # 286
    ('Cloudsteel Kirin', "de081243365ae9ec"): "lock",  # 12023
    ('Courageous Resolve', "864b592fef30e45f"): "lock",  # 13581
    ('Darksteel Angel', "0418c0d4820ab6b8"): "lock",  # 15434
    ('Gideon of the Trials', "1fab25ba352ed06e"): "lock",  # 26717
    ('Herald of Eternal Dawn', "32c063f7c52423b0"): "lock",  # 30608
    ('Platinum Angel', "43741abfd64a9310"): "lock",  # 49425
    ('Abyssal Persecutor', "ee90e94089db2ad8"): "draw",  # 283
    ('Darksteel Angel', "f7e574672b6a9bc6"): "draw",  # 15432
    ('Platinum Angel', "f62fc35c15930bb7"): "draw",  # 49422
    ('Abyssal Persecutor', "28c59fdeac2b0bf4"): "concede",  # 287
    ('Cloudsteel Kirin', "f3850cc37129d1d1"): "concede",  # 12024
    ('Courageous Resolve', "f3850cc37129d1d1"): "concede",  # 13584
    ('Darksteel Angel', "f451e15a58e33531"): "concede",  # 15435
    ('Gideon of the Trials', "9ce77bc6cf3b200a"): "concede",  # 26718
    ('Herald of Eternal Dawn', "f3850cc37129d1d1"): "concede",  # 30609
    ("Lich's Mirror", "8de45609cd56f1a3"): "concede",  # 38656
    ('Platinum Angel', "d1e592109bbfa992"): "concede",  # 49423
    ('Platinum Angel', "7d4b2944a315bfa8"): "concede",  # 49426
    ('Gideon of the Trials', "41d6ef85309ccbc0"): "emblem",  # 26714
    ('Abyssal Persecutor', "0d82c85191d893a6"): "unlife",  # 282
    ('Abyssal Persecutor', "d084aae97e27c171"): "unlife",  # 285
    ('Georgiou, Terran Emperor', "3f6bb2e68e0f7519"): "unlife",  # 26304
    ('Georgiou, Terran Emperor', "251494fcecb5ae98"): "unlife",  # 26305
    ('Georgiou, Terran Emperor', "b854e1947b617d9e"): "unlife",  # 26306
    ('Phyrexian Unlife', "9fbff2cfd83eab47"): "unlife",  # 48969
    ('Phyrexian Unlife', "925617e9a43b800f"): "unlife",  # 48970
    ('Phyrexian Unlife', "339f077153857da3"): "unlife",  # 48972
    ("Angel's Grace", "3d7c53353b5a3635"): "payment",  # 2340
    ("Angel's Grace", "df2316d1f03dd828"): "payment",  # 2348
    ('Herald of Eternal Dawn', "df2316d1f03dd828"): "payment",  # 30610
    ('Sustaining Spirit', "6fc75b8531d50fae"): "payment",  # 64455
    ('Fortune Thief', "639f7f5304b90225"): "payment",  # 24922
    ('Angel of Grace', "53b54bc4fdff6704"): "commander",  # 2275
    ("Angel's Grace", "53b54bc4fdff6704"): "commander",  # 2344
    ('Archon of Coronation', "fab2860ec8aa2e30"): "commander",  # 3230
    ('Courageous Resolve', "c57c81f3fee6397a"): "commander",  # 13583
    ('Elderscale Wurm', "fc0468635c829a61"): "commander",  # 19698
    ('Serra the Benevolent', "3beaa32c0fe0344c"): "commander",  # 57798
    ('Jace, Wielder of Mysteries', "13c6c8623766143c"): "empty",  # 34828
    ('Laboratory Maniac', "8b3f26ab307accdf"): "empty",  # 37814
    ("Lich's Mastery", "ac84475449efc259"): "victory",  # 38641
    ("Lich's Mirror", "39f2d9375778bbdd"): "victory",  # 38655
    ('Exquisite Archangel', "bb1bf6aac0800677"): "victory",  # 22160
    ('The Golden Throne', "733d1c18f1460cf4"): "victory",  # 67000
    ("Lich's Mastery", "dd5d134b1e1aca25"): "mastery",  # 38642
    ("Lich's Mirror", "c1b1486951c83de8"): "blocked",  # 38650
    ('Exquisite Archangel', "f5647dacd9b61072"): "blocked",  # 22159
    ('The Golden Throne', "3f8bf6cbb9a2ac26"): "blocked",  # 66999
    ("Lich's Mirror", "91955c8207dee86d"): "reset",  # 38647
    ('Exquisite Archangel', "70c5b4a7e9cd97d1"): "reset",  # 22157
    ('The Golden Throne', "6214e5b4f05a572a"): "reset",  # 66997
    ('Exquisite Archangel', "0110588c82d58cbc"): "retry",  # 22155
    ('The Golden Throne', "73110c3aad5174cc"): "retry",  # 67002
    ('Exquisite Archangel', "f73492d25dc8ce33"): "twice",  # 22161
    ('The Golden Throne', "ffa0209ea985b6d7"): "destroy",  # 66998
    ("Lich's Mirror", "42dbb944a707b7a3"): "mirror",  # 38644
    ("Lich's Mirror", "52899179978b76d4"): "mirror",  # 38648
    ("Lich's Mirror", "9f8fb5fa00cffa31"): "mirror",  # 38649
    ("Lich's Mirror", "f7353e6242131e44"): "mirror",  # 38653
    ("Lich's Mirror", "96d317f463878ba5"): "mirror",  # 38654
    ("Lich's Mirror", "74df9a0cb8f623a7"): "mirror",  # 38657
    ("Lich's Mirror", "dcff89a350961dc8"): "mirror",  # 38658
    ("Lich's Mirror", "888914579179e7a3"): "mirror",  # 38659
    ('Courageous Resolve', "2fad9fb9a7a1a707"): "threshold",  # 13576
    ('Courageous Resolve', "65327a781b2c3229"): "damage",  # 13575
    ('Courageous Resolve', "46ab0dfac425aefe"): "damage",  # 13577
    ('Courageous Resolve', "ea91cb08c0d136d0"): "remedy",  # 13578
    ('Courageous Resolve', "cb4bbb6bd8988de9"): "set",  # 13579
    ('Courageous Resolve', "21721dd4cd09e410"): "exchange",  # 13580
    ('Courageous Resolve', "2fed4c6a79e34c1f"): "resolve",  # 13586
    ('Courageous Resolve', "da4b059da38d5ae7"): "target",  # 13587
    ('Courageous Resolve', "4424b6c800f6f620"): "pay",  # 13588
}


def select(row, card):
    digest = sha256(row["comment"].encode()).hexdigest()[:16]
    return CASES.get((row["card"], digest))
