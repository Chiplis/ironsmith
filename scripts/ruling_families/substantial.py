"""Damage-trigger timing, source ownership and simultaneous damage."""
from hashlib import sha256

CASES = {
    ('Boros Reckoner', "9fcd5f6687e38af1"): "blocked",  # 7999
    ('Dromad Purebred', "21ddaf2e18fdc599"): "blocked",  # 18618
    ('Flumph', "17b24fabead67e26"): "blocked",  # 24548
    ('Rite of Passage', "3bf77cb862208d14"): "blocked",  # 54273
    ('Volatile Rig', "1134a63d690302e8"): "blocked",  # 73680
    ('Zalto, Fire Giant Duke', "9e9a3a9b6e65ba20"): "blocked",  # 76621
    ('Elesh Norn // The Argent Etchings', "56d06f837cb95448"): "blocked",  # 19899
    ('Angel of Deliverance', "28be4002e9984cd7"): "dealt",  # 2255
    ('Angel of Deliverance', "762f2215f641b69a"): "dealt",  # 2256
    ('Angel of Deliverance', "cdf9638a5f09f775"): "dealt",  # 2258
    ('Briarbridge Patrol', "3b9d16787a6ebd21"): "dealt",  # 8500
    ('Firedrinker Satyr', "51c9e6595a2c1bcf"): "lethal",  # 23937
    ('Truefire Captain', "1464dc4b59f0273f"): "lethal",  # 69975
    ('Illusory Ambusher', "1dfa0a5163b61b54"): "lethal",  # 32410
    ('Phyrexian Obliterator', "04d83036409544f6"): "lethal",  # 48935
    ('Silverclad Ferocidons', "7504881a36afb987"): "lethal",  # 59241
    ('Wall of Limbs', "350846b054647dc8"): "lethal",  # 74059
    ('Mikaeus, the Unhallowed', "9a034575770be99b"): "lethal",  # 42144
    ('Blood Cultist', "e5a2f0414e703e22"): "graves",  # 7056
    ('Rot Wolf', "23c0017495dd255f"): "graves",  # 54947
    ('Sengir Vampire', "d96538ce501ebfd2"): "graves",  # 57591
    ('Vampiric Sliver', "c142cf4a52266178"): "graves",  # 72109
    ('Vampiric Sliver', "6040608671d56903"): "graves",  # 72110
    ('Vampiric Sliver', "c962e585ba90f098"): "graves",  # 72111
    ('Blaze Commando', "f753f615934a0290"): "mass",  # 6722
    ('Bloodfeather Phoenix', "69dcd00102dc460d"): "mass",  # 7226
    ('Elesh Norn // The Argent Etchings', "8e8a1117367cff87"): "mass",  # 19898
    ('Flameblade Angel', "f69a03a02fb07049"): "mass",  # 24116
    ('Kazarov, Sengir Pureblood', "7c8dd63a6cb66cde"): "mass",  # 36289
    ('Kazarov, Sengir Pureblood', "0792304d8f8db651"): "mass",  # 36291
    ('Pestilence Demon', "8be923f206ecf253"): "mass",  # 48571
    ('Syr Carah, the Bold', "c93ea0574a136351"): "mass",  # 64924
    ('Wrathful Raptors', "907cc0c539eb4122"): "mass",  # 76062
    ('Dragon Tempest', "dfd35cfc52f7e563"): "dragons",  # 18152
    ('Scourge of Valkas', "609105a2879b3778"): "dragons",  # 56752
    ('Dromoka, the Eternal', "65644ff359e8f42d"): "dragons",  # 18638
    ('Silumgar, the Drifting Death', "fc9c3b11bbe0379e"): "dragons",  # 59213
    ('The Ur-Dragon', "a548f18c370a7ff0"): "dragons",  # 67594
    ('The Ur-Dragon', "0389daadfcb37ec5"): "dragons",  # 67595
    ('The Ur-Dragon', "df255b1431d012ca"): "dragons",  # 67596
    ('The Ur-Dragon', "2ef1c2cc4b2a619a"): "dragons",  # 67597
    ('Awaken the Sky Tyrant', "a9c6d368c39e377a"): "attacks",  # 4628
    ("Azor's Elocutors", "c4ba791527a8501e"): "attacks",  # 4708
    ('Mindblade Render', "cb3aa86d69e8747f"): "attacks",  # 42275
    ('Quest for Pure Flame', "703b7a0565825e6c"): "attacks",  # 51239
    ('Strixhaven Stadium', "17f0ac602039864c"): "attacks",  # 63371
    ('Strixhaven Stadium', "ec4c99d7c88de06b"): "attacks",  # 63374
    ('Lu Xun, Scholar General', "83ef3f28d02f0bc5"): "event",  # 39820
    ('Nicol Bolas', "c35913bcb9f46a66"): "event",  # 45152
    ('No Mercy', "1d9e29d8c53e2136"): "event",  # 45626
    ('Farsight Mask', "d228940963519e36"): "event",  # 22850
    ('Michiko Konda, Truth Seeker', "320bea674151a3c8"): "event",  # 42027
    ('Ruinous Minotaur', "63d7c5b6a848e7f7"): "event",  # 55130
    ('Restore the Peace', "4dd26e7caa67450a"): "event",  # 53500
    ('Brash Taunter', "966485dc91e4621c"): "event",  # 8290
    ('Forge Devil', "f3f615c1bbb8231f"): "event",  # 24778
    ('Volcano Hellion', "32e7d6f94e1c56c3"): "event",  # 73738
    ('Dunerider Outlaw', "c0facb542f867605"): "end",  # 18897
    ('Dunerider Outlaw', "7a3521b868fb82ee"): "end",  # 18898
    ('Dunerider Outlaw', "2de4999e5e21962e"): "end",  # 18899
    ('Whirling Dervish', "2de4999e5e21962e"): "end",  # 74942
    ('Whirling Dervish', "9eb98a5fca195a06"): "end",  # 74943
    ('Whirling Dervish', "e45650a8d635768b"): "end",  # 74944
    ('Savage Gorger', "5e22c6eeec658f51"): "end",  # 56340
    ('Armadillo Cloak', "a4bba5b2183ce8ff"): "life",  # 3469
    ('Vampiric Link', "a3a28e0bfe32f111"): "life",  # 72108
    ('Blood Seeker', "2b2879ab9dbe9f98"): "life",  # 7097
    ('Vizkopa Guildmage', "89a56d7589ed29a4"): "life",  # 73513
    ('Sanguine Bond', "cbc2efe084117b8f"): "life",  # 56019
    ('Vito, Thorn of the Dusk Rose', "6e54b61ff78bd846"): "life",  # 73410
}


def select(row, card):
    digest = sha256(row["comment"].encode()).hexdigest()[:16]
    return CASES.get((row["card"], digest))
