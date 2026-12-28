"""Fight participants, damage attribution and timing."""
from hashlib import sha256


_CASES = {
    ('Ace, Fearless Rebel', "72a049725a69a38d"): "choice",  # 376
    ('Arlinn Kord // Arlinn, Embraced by the Moon', "701a24990f83ff1b"): "power",  # 3444
    ('Barrage Tyrant', "5619400665c3d672"): "gear",  # 5296
    ('Barrage of Expendables', "e85facc71a77c753"): "gear",  # 5304
    ('Barroom Brawl', "0258c0778d0da446"): "bar",  # 5338
    ('Blazing Sunsteel', "c0f9ada1a457b31e"): "gear",  # 6759
    ('Blazing Torch', "cfd87e723252478c"): "gear",  # 6763
    ('Bloodfeather Phoenix', "7da33e7900f71760"): "source",  # 7227
    ('Boxing Ring', "78040a492a4638f5"): "source",  # 8137
    ('Cherished Hatchling', "cfcfe6f9652d2249"): "choice",  # 11155
    ('Cragganwick Cremator', "006c0953768289b7"): "power",  # 13852
    ('Curiosity', "cc9e9f26bd4d97f4"): "aura",  # 14638
    ('Curiosity', "56db977f43727c0f"): "aura",  # 14639
    ('Curiosity', "b071d0faa9710b8f"): "aura",  # 14640
    ('Curse of the Werefox', "3c9dd1782fae9597"): "predation",  # 14808
    ('Dead Reckoning', "3f7d0c287e1b1b48"): "power",  # 15719
    ("Dragon's Fire", "323fb38ccaa1a5aa"): "power",  # 18186
    ('Earth Rumble', "62e6ee1fc837ecc6"): "predation",  # 19233
    ('Enter the God-Eternals', "0d156c950903dcca"): "god",  # 20918
    ('Enter the God-Eternals', "5203c9715aa2df1c"): "god",  # 20920
    ('Enter the God-Eternals', "9a81b44386eb2a9b"): "god",  # 20921
    ('Enter the God-Eternals', "939f1b1f2b8bff58"): "god",  # 20924
    ("Ezuri's Predation", "b0fbbdd87bf82ca1"): "predation",  # 22313
    ('Fight to the Death', "621242b38545fde5"): "death",  # 23632
    ('Fight to the Death', "68e2798680f9fdc3"): "death",  # 23633
    ('Fire Servant', "8383b1e476781b41"): "source",  # 23877
    ('Flame Channeler // Embodiment of Flame', "1dc3fc365157fd42"): "source",  # 24083
    ('Form of the Dinosaur', "834ef22488094cb2"): "choice",  # 24838
    ('Frontier Siege', "fad6bc0468eb2a8b"): "choice",  # 25254
    ('Gargos, Vicious Watcher', "f5c31a5673c9e0e2"): "choice",  # 25915
    ('Grothama, All-Devouring', "063fe8d73cf89eac"): "grothama",  # 28976
    ('Grothama, All-Devouring', "03b1c12553f13d15"): "grothama",  # 28977
    ('Grothama, All-Devouring', "3b36f92e0f4a3740"): "grothama",  # 28978
    ('Grothama, All-Devouring', "566173ed721120dc"): "grothama",  # 28979
    ('Guild Feud', "7bfc86747401bee6"): "choice",  # 29308
    ('Guild Feud', "bf960d93c8fd572a"): "choice",  # 29310
    ('Heart-Piercer Bow', "941f47a0bcc60da7"): "gear",  # 30215
    ('Keen Sense', "253d2a910acb132f"): "aura",  # 36332
    ('Kiora, Master of the Depths', "efbecf98a03b0bb5"): "choice",  # 36951
    ('Lord of Extinction', "ecbbf5bbd512dc57"): "power",  # 39582
    ('Malamet Battle Glyph', "7678b53fa9cfe323"): "predation",  # 40512
    ('Mask of Immolation', "4b56eebd8a6dd4af"): "gear",  # 41112
    ('Neyith of the Dire Hunt', "2e96b5efacbe4644"): "source",  # 45115
    ('Ophidian Eye', "a8f09bca03afee23"): "aura",  # 46963
    ('Razor Boomerang', "3ab02937ff221b77"): "gear",  # 52325
    ('Rem Karolus, Stalwart Slayer', "8660448aea62a643"): "source",  # 53050
    ("Sorcerer's Wand", "4527b304f57d627e"): "gear",  # 60803
    ('Soul-Scar Mage', "0f7d6cd59e0cc0a1"): "source",  # 61005
    ('Spirit Link', "efb29d1d4467ff57"): "aura",  # 61751
    ('Strax, Sontaran Nurse', "b696d3c2aec55e03"): "choice",  # 63192
    ('Strax, Sontaran Nurse', "74e671f5acb5c623"): "choice",  # 63193
    ('Sunfire Torch', "a6275cf091253e60"): "gear",  # 64101
    ('Swans of Bryn Argoll', "16feb8755c933c78"): "source",  # 64513
    ('Swans of Bryn Argoll', "aada340c5c005b2e"): "source",  # 64514
    ('Swans of Bryn Argoll', "8934b18635a176c1"): "source",  # 64515
    ('Throwing Knife', "4c5f78172a68e02e"): "gear",  # 68304
    ("Toralf, God of Fury // Toralf's Hammer", "5bf2b414c2de52f2"): "gear",  # 69145
    ('Ulrich of the Krallenhorde // Ulrich, Uncontested Alpha', "49c5630e59559013"): "choice",  # 70899
    ('Undercity Uprising', "2f11f5d2050a7a86"): "predation",  # 71149
    ('Vorinclex // The Grand Evolution', "2f0155c672c96d1b"): "choice",  # 73872
}


def select(row, card):
    text = " ".join(row["comment"].split())
    return _CASES.get((row["card"], sha256(text.encode()).hexdigest()[:16]))
