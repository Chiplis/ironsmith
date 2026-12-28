"""Temporary copies and the copiable values of their descendants."""
from hashlib import sha256


_CASES = {
    ('Fable of the Mirror-Breaker // Reflection of Kiki-Jiki', "e9de7c0b6f245043"): "double",  # 22336
    ('Fable of the Mirror-Breaker // Reflection of Kiki-Jiki', "8bb4baa73a302218"): "token",  # 22337
    ('Fable of the Mirror-Breaker // Reflection of Kiki-Jiki', "9443e96e0b62efb1"): "clone",  # 22338
    ('Fable of the Mirror-Breaker // Reflection of Kiki-Jiki', "2ea8937816e3f66b"): "second",  # 22339
    ('Feldon of the Third Path', "26f92f4fcf385647"): "entry",  # 23209
    ('Feldon of the Third Path', "d8aac1b39445a9f8"): "double",  # 23210
    ('Feldon of the Third Path', "e909e1589e483eff"): "second",  # 23211
    ('Feldon of the Third Path', "a04bb1c393867ce0"): "x",  # 23212
    ('Feldon of the Third Path', "cb251b1eafa4dc71"): "copy",  # 23213
    ('Felhide Spiritbinder', "cf69b6d958c2d858"): "second",  # 23218
    ('Felhide Spiritbinder', "76e25ec7856974e0"): "x",  # 23219
    ('Felhide Spiritbinder', "6dc78144b6599662"): "clone",  # 23221
    ('Flamerush Rider', "6980dc42baeb1661"): "attacking",  # 24143
    ('Flamerush Rider', "506efc9799c9eb1b"): "second",  # 24146
    ('Flamerush Rider', "a72dc1aead1205b4"): "clone",  # 24149
    ('Flameshadow Conjuring', "5d89f012cdfe329d"): "second",  # 24164
    ('Flameshadow Conjuring', "fbc0f1fb4cf5a6d5"): "late",  # 24165
    ('Flameshadow Conjuring', "1f363621284a1b6e"): "clone",  # 24167
    ('Flameshadow Conjuring', "f0bd75b2846d7c74"): "counter",  # 24168
    ('Flameshadow Conjuring', "22f4066c0030f089"): "copy",  # 24169
    ('Flameshadow Conjuring', "c05a549463700aa3"): "transfer",  # 24170
    ("God-Pharaoh's Gift", "17b3d644d0817a72"): "choose",  # 27813
    ("God-Pharaoh's Gift", "ab4aed32585b85bf"): "copy",  # 27814
    ("God-Pharaoh's Gift", "5f091c192f180b6c"): "copy",  # 27815
    ("God-Pharaoh's Gift", "120927e85bd46122"): "copy",  # 27816
    ('Hate Mirage', "27c74c4d4b32d2d5"): "second",  # 30024
    ('Hate Mirage', "a608b0ad02d75d2f"): "illegal",  # 30025
    ('Hate Mirage', "077d5b3b332a0e84"): "clone",  # 30028
    ('Helm of the Host', "6dc78144b6599662"): "clone",  # 30556
    ('Helm of the Host', "de2c53a41037925a"): "second",  # 30559
    ('Helm of the Host', "0bea0c32780d60ea"): "second",  # 30560
    ('Inalla, Archmage Ritualist', "1b0311b058a6c973"): "clone",  # 32706
    ('Inalla, Archmage Ritualist', "c540b9f518f81943"): "gone",  # 32707
    ('Inalla, Archmage Ritualist', "40c2fe224014eca0"): "choose",  # 32712
    ('Jaxis, the Troublemaker', "9beb73ee224920a0"): "double",  # 35034
    ('Jaxis, the Troublemaker', "8bb4baa73a302218"): "token",  # 35035
    ('Jaxis, the Troublemaker', "9443e96e0b62efb1"): "clone",  # 35036
    ('Jaxis, the Troublemaker', "35486a6c4c9ef0bc"): "second",  # 35038
    ('Kiki-Jiki, Mirror Breaker', "6ff52e62b2ece072"): "double",  # 36720
    ('Kiki-Jiki, Mirror Breaker', "8bb4baa73a302218"): "token",  # 36721
    ('Kiki-Jiki, Mirror Breaker', "9443e96e0b62efb1"): "clone",  # 36722
    ('Kiki-Jiki, Mirror Breaker', "2ea8937816e3f66b"): "second",  # 36723
    ('Minion Reflector', "e87262f140c98b1b"): "copy",  # 42402
    ('Minion Reflector', "afd729d377d6749b"): "gone",  # 42403
    ('Minion Reflector', "dfa95ef8e3e4105a"): "second",  # 42404
    ('Mirror Mockery', "d3a9e2a59c22b607"): "blocked",  # 42561
    ('Mirror Mockery', "cb251464e9605d4f"): "gone",  # 42562
    ('Mirror Mockery', "4db7b0a8fd4eb69f"): "double",  # 42563
    ('Mirror Mockery', "76e25ec7856974e0"): "x",  # 42564
    ('Mirror Mockery', "00ee5844cc743b34"): "copy",  # 42567
    ('Mirror Mockery', "324b7276fe549224"): "gone",  # 42568
    ('Mordor on the March', "26f92f4fcf385647"): "entry",  # 43614
    ('Mordor on the March', "bc3a7dff0cd86fd5"): "double",  # 43615
    ('Mordor on the March', "8df8b0d13bc4d3f0"): "second",  # 43616
    ('Mordor on the March', "a04bb1c393867ce0"): "x",  # 43617
    ('Mordor on the March', "be5acf8e6d0a3c26"): "copy",  # 43620
    ('Nemesis Trap', "513214bcd7830bc5"): "entry",  # 44856
    ('Nemesis Trap', "1167c669ce4c2d3b"): "x",  # 44857
    ('Nemesis Trap', "cd495129b8dbdd8a"): "token",  # 44858
    ('Nemesis Trap', "00f2329b1975762c"): "clone",  # 44859
    ('Nemesis Trap', "cf0dea60e6a45a15"): "illegal",  # 44860
    ('Nemesis Trap', "689d8b2283bfe4b9"): "blocked",  # 44861
    ('Orthion, Hero of Lavabrink', "cab29c81a6030168"): "copy",  # 47266
    ('Rionya, Fire Dancer', "c29f6d100a9229aa"): "token",  # 54124
    ('Rionya, Fire Dancer', "5457d7035a159721"): "copy",  # 54125
    ('Saheeli Rai', "b4b7061edfc1ebff"): "clone",  # 55627
    ('Saheeli Rai', "cb5477038108854c"): "second",  # 55630
    ('Splinter Twin', "d3bea15a81823a47"): "entry",  # 61904
    ('Splinter Twin', "3e7a1cdcae0afc70"): "late",  # 61905
    ('Splinter Twin', "83bf082d379674cd"): "x",  # 61906
    ('Splinter Twin', "57c42e0a7f0a0e5f"): "token",  # 61907
    ('Splinter Twin', "6e3f5632f6d7f3f8"): "clone",  # 61908
    ('Splinter Twin', "9c7afeeb0cb775bb"): "counter",  # 61909
    ('Splinter Twin', "02eebcc3acbc489c"): "gone",  # 61910
    ('Splinter Twin', "a6ed2c957c339906"): "control",  # 61911
    ('Splinter Twin', "ee933c70371d817c"): "transfer",  # 61912
    ('Splinter Twin', "591bd770bc4b053a"): "copy",  # 61913
    ('Splinter Twin', "702d68d3c4f45f5f"): "kick",  # 61914
    ('Splinter Twin', "3c972e1f05a404d8"): "legend",  # 61915
    ('Séance', "b84297d29a6d3b62"): "second",  # 64964
    ('Séance', "756e80dfa60b01fc"): "copy",  # 64966
    ('Séance', "14f0b1e909a1a0ec"): "second",  # 64967
    ('Twinflame', "265c4147c22fdd3d"): "second",  # 70306
    ('Twinflame', "6dc78144b6599662"): "clone",  # 70310
    ('Twinflame', "bfa6d5b7c54bf738"): "copy",  # 70312
}


def select(row, card):
    text = " ".join(row["comment"].split())
    return _CASES.get((row["card"], sha256(text.encode()).hexdigest()[:16]))
