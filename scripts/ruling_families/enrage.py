"""Named combat and damage rulings. Exact comment fingerprints protect against edits."""
from hashlib import sha256


_CASES = {
    ('Adept Watershaper', "258db1b8a7c89580"): "lord",  # 544
    ('Aeon Chronicler', "e740a4b52434796e"): "hand",  # 667
    ('Aerith Gainsborough', "5e65d5595620fd2f"): "gain",  # 729
    ("Ajani's Pridemate", "ab70fe5c0922acf5"): "gain",  # 1319
    ('Anara, Wolvid Familiar', "87d06e014976ac4f"): "lord",  # 2105
    ('Angel of Vitality', "c4770f051ae863d6"): "life",  # 2323
    ('Anowon, the Ruin Thief', "4ef38957d33d5811"): "lord",  # 2580
    ('Archangel of Thune', "98e0660b218a7df0"): "gain",  # 3092
    ('Arvad the Cursed', "acd72ad74e65ec82"): "lord",  # 3727
    ('Ashaya, Soul of the Wild', "59777096b3b5d3e4"): "land",  # 3788
    ('Augmenter Pugilist // Echoing Equation', "419f9109741aa926"): "land",  # 4238
    ('Avacyn, Angel of Hope', "76d316509a696c55"): "lord",  # 4447
    ('Barbed Servitor', "e27fafbe5cbcca9c"): "loss",  # 5220
    ('Bellowing Aegisaur', "cb9ae9f5534a5b47"): "lethal",  # 5926
    ('Bellowing Aegisaur', "33726d2565e3ea47"): "batch",  # 5927
    ('Benalish Commander', "13f1b6a362ce6bd4"): "ally",  # 5990
    ('Benalish Marshal', "5222af95d3161950"): "lord",  # 6032
    ('Billowing Shriekmass', "2ee63648722e4ede"): "grave",  # 6347
    ('Bloodthirsty Aerialist', "22bb0417c64a91e3"): "gain",  # 7340
    ('Bottle-Cap Blast', "118adb508460b1f9"): "excess",  # 8067
    ('Brash Taunter', "ba2d8ee4489294c1"): "loss",  # 8291
    ('Brass Herald', "938439dfb955adfd"): "lord",  # 8292
    ('Cacophodon', "41a361b01ce43154"): "lethal",  # 9233
    ('Cacophodon', "33726d2565e3ea47"): "batch",  # 9234
    ('Call the Spirit Dragons', "b8852bbd0ca9967f"): "lord",  # 9435
    ('Canopy Tactician', "ad3a1e3d5c11183e"): "lord",  # 9645
    ('Celestial Crusader', "d2c8563116f58344"): "lord",  # 10414
    ('Celestial Messenger', "bd3d6a34bc5bc975"): "walker",  # 10447
    ('Celestial Unicorn', "cd9955c1c3d29bef"): "gain",  # 10456
    ('Charging War Boar', "6f49ccc523de30e3"): "walker",  # 11014
    ('Chief of the Foundry', "5c4841978e538e46"): "lord",  # 11178
    ('Christine Chapel, Combat Medic', "d87c7343cc6feefa"): "gain",  # 11350
    ('Corsair Captain', "5898bd68a4899ffb"): "lord",  # 13432
    ('Court Cleric', "9cc8f5f2a30007d4"): "walker",  # 13611
    ('Crested Sunmare', "71083cacc6381697"): "lord",  # 14011
    ('Crovax, Ascendant Hero', "c32c690f4066f78b"): "lord",  # 14117
    ('Crusader of Odric', "ca90856b22035d3e"): "ally",  # 14253
    ('Cynette, Jelly Drover', "a1e5376d961c96a6"): "lord",  # 15019
    ('Darksteel Forge', "939cd7ad9c88fe9c"): "lord",  # 15441
    ('Darksteel Splicer', "b2dac7d46e10d2c7"): "lord",  # 15460
    ('Daxos, Blessed by the Sun', "0d4e8b3b2b50cca0"): "devotion",  # 15622
    ('Deadeye Plunderers', "69ef8f94b28453e9"): "ally",  # 15756
    ('Death Baron', "bd02350e38e0bcd6"): "lord",  # 15844
    ('Deathcoil Wurm', "0e0869d24c7b2caa"): "bypass",  # 15926
    ('Divine Sacrament', "cc4ef99ad7f76080"): "lord",  # 17593
    ("Dovin's Automaton", "782a76475e535f8b"): "walker",  # 18016
    ('Dr. Beverly Crusher', "a8e2bca1d3894790"): "gain",  # 18057
    ("Dragon's Rage Channeler", "b5f44ed042179198"): "grave",  # 18190
    ('Dragonloft Idol', "10f4f305d3ec915b"): "ally",  # 18217
    ('Dreadwing Scavenger', "10525b7cd9c1853e"): "grave",  # 18457
    ('Dropkick Bomber', "3172b9dd82642422"): "lord",  # 18651
    ('Drover of the Mighty', "e76ca8eaddc97603"): "ally",  # 18667
    ("Elenda's Hierophant", "30f40733d40b5653"): "gain",  # 19879
    ('Empyrean Eagle', "9a958277be40532d"): "lord",  # 20584
    ('Essence Channeler', "62977b330f4dd3fd"): "gain",  # 21396
    ('Exemplar of Light', "02da9cb57ee64b71"): "gain",  # 21885
    ('Fecund Greenshell', "b74a969484add6a2"): "land",  # 23171
    ('Feline Sovereign', "ec13bd58bb7453d3"): "lord",  # 23247
    ('Fiend Artisan', "938d07f1da94c868"): "grave",  # 23516
    ('Fiendish Panda', "9e33fb4a49d942f5"): "gain",  # 23530
    ('Flame Spill', "14debb7714101efb"): "excess",  # 24098
    ('Frilled Deathspitter', "41a361b01ce43154"): "lethal",  # 25128
    ('Frilled Deathspitter', "33726d2565e3ea47"): "batch",  # 25129
    ('Frilled Deathspitter', "3a79f4b4e4193af7"): "loss",  # 25130
    ('Gathan Raiders', "417b59b8703352c3"): "draw",  # 26032
    ('General Kudro of Drannith', "b16664bbbdeea77d"): "lord",  # 26178
    ("General's Enforcer", "cf77ec88602844d5"): "lord",  # 26187
    ("Gideon's Company", "e215cc27a3f1cc01"): "gain",  # 26722
    ('Gigantoad', "b774909c02c279e2"): "land",  # 26807
    ('Goblin Negotiation', "118adb508460b1f9"): "excess",  # 27687
    ('Goblin Negotiation', "5bb6f270ab130d91"): "excess",  # 27688
    ('Goblin Trashmaster', "37e39b95f7de4533"): "lord",  # 27743
    ('Grand Architect', "7b0aae3d82118b39"): "lord",  # 28266
    ('Grim Strider', "4735afdbd1771396"): "draw",  # 28833
    ('Harmonious Archon', "61456f448be68b94"): "lord",  # 29905
    ('Heliod, Sun-Crowned', "f129e103f9e832f5"): "gain",  # 30452
    ('Hell to Pay', "118adb508460b1f9"): "excess",  # 30482
    ('Hell to Pay', "3ad6b51dfa5e6fac"): "excess",  # 30483
    ('Honor Troll', "9fccaae3653434ea"): "life",  # 31349
    ('Imperial Ceratops', "41a361b01ce43154"): "lethal",  # 32548
    ('Imperial Ceratops', "33726d2565e3ea47"): "batch",  # 32549
    ('Imperial Ceratops', "85565faa7027b52a"): "loss",  # 32550
    ('Imperious Perfect', "3e011124f649c7ac"): "lord",  # 32570
    ('Indoraptor, the Perfect Hybrid', "33726d2565e3ea47"): "batch",  # 32861
    ('Kargan Warleader', "65149e86c87b87bb"): "lord",  # 35982
    ('King of the Pride', "8862dd08252ef569"): "lord",  # 36875
    ('Knight Exemplar', "58048e14f3bbe65b"): "lord",  # 37150
    ('Kolvori, God of Kinship // The Ringhart Crest', "1b1c52eca6d4ea00"): "ally",  # 37344
    ("Kumena's Speaker", "3090bf82709aa95e"): "ally",  # 37726
    ('Lacerate Flesh', "3bd93a748e52f3b2"): "excess",  # 37859
    ('Lancers en-Kor', "9990a16851576e33"): "trample",  # 37951
    ('Legion Lieutenant', "fc12b3c4310cfdd7"): "lord",  # 38355
    ('Leonardo, Cutting Edge', "3666ad81d0bf1ff7"): "gain",  # 38419
    ('Leyline of Hope', "719fc99942d84dea"): "lord",  # 38554
    ('Lone Wolf', "0e0869d24c7b2caa"): "bypass",  # 39458
    ('Lyra Dawnbringer', "2a76d453c64b2558"): "lord",  # 40074
    ('Lyra, Archangel of Dawn', "e02334a51f6aa57b"): "gain",  # 40076
    ('MJ, Rising Star', "48871c23a0387226"): "gain",  # 40096
    ('Maja, Bretagard Protector', "61f5d02bba73502b"): "lord",  # 40432
    ('Master Splicer', "834800b3cccde941"): "lord",  # 41201
    ('Master of Etherium', "bfc49a0284b6661d"): "lord",  # 41224
    ('Master of the Pearl Trident', "afdb7a6715a89145"): "lord",  # 41256
    ('Merfolk Mistbinder', "610ad791fe3e577c"): "lord",  # 41768
    ('Midnight Entourage', "23e047fdc7c4e74d"): "lord",  # 42060
    ('Minwu, White Mage', "910be66a8e9c5b67"): "gain",  # 42438
    ("Mirari's Wake", "89e30e62120a21cd"): "lord",  # 42466
    ('Morophon, the Boundless', "183e49f7cdda23a8"): "lord",  # 43665
    ('Mystic Enforcer', "564a52cccf07743c"): "grave",  # 44191
    ('Mystic Zealot', "b101845280bce215"): "grave",  # 44232
    ('Naru Meha, Master Wizard', "bb893da06dd5af22"): "lord",  # 44559
    ('Needletooth Raptor', "41a361b01ce43154"): "lethal",  # 44800
    ('Needletooth Raptor', "33726d2565e3ea47"): "batch",  # 44801
    ('Neelix, Moral Support', "f26acaef09f10664"): "gain",  # 44812
    ('Nested Ghoul', "148402b36a12c441"): "batch",  # 44922
    ('Nightpack Ambusher', "9db9547223376b43"): "lord",  # 45290
    ('Nomads en-Kor', "9990a16851576e33"): "trample",  # 45722
    ('Nut Collector', "00ad4aa43ee7289f"): "grave",  # 45938
    ('Nykthos Paragon', "5ee67127a342455f"): "gain",  # 45944
    ('Orbital Plunge', "118adb508460b1f9"): "excess",  # 47070
    ('Overgrown Armasaur', "41a361b01ce43154"): "lethal",  # 47532
    ('Overgrown Armasaur', "33726d2565e3ea47"): "batch",  # 47533
    ('Overwhelming Victory', "118adb508460b1f9"): "excess",  # 47613
    ('Pack Leader', "1cc2f7f6779136ac"): "lord",  # 47683
    ('Pigment Storm', "118adb508460b1f9"): "excess",  # 49045
    ('Polyraptor', "cb9ae9f5534a5b47"): "lethal",  # 49625
    ('Polyraptor', "33726d2565e3ea47"): "batch",  # 49626
    ('Predatory Wurm', "18801bb3bd1ec300"): "walker",  # 49926
    ('Pride Sovereign', "b0130c4ef38d933d"): "ally",  # 50012
    ('Pride of Lions', "0e0869d24c7b2caa"): "bypass",  # 50023
    ("Qala, Ajani's Pridemate", "761194945e81d419"): "gain",  # 51059
    ('Rally the Ranks', "a6dec3263e6fb5f1"): "lord",  # 51841
    ('Ram Through', "14debb7714101efb"): "excess",  # 51846
    ('Ranging Raptors', "cb9ae9f5534a5b47"): "lethal",  # 51991
    ('Ranging Raptors', "33726d2565e3ea47"): "batch",  # 51992
    ('Raphael, Ninja Destroyer', "73933dc7bf08b791"): "lethal",  # 52038
    ('Raphael, Ninja Destroyer', "aae8a0db152342ea"): "batch",  # 52039
    ('Raptor Hatchling', "41a361b01ce43154"): "lethal",  # 52063
    ('Raptor Hatchling', "33726d2565e3ea47"): "batch",  # 52064
    ('Ravenous Daggertooth', "0282e1958988d4d5"): "loss",  # 52236
    ('Ravenous Daggertooth', "41a361b01ce43154"): "lethal",  # 52237
    ('Ravenous Daggertooth', "33726d2565e3ea47"): "batch",  # 52238
    ('Ravos, Soultender', "53f3d8a2acfb7b2e"): "lord",  # 52272
    ('Relentless Rats', "3fb7bde6ecf51cfa"): "duplicate",  # 52981
    ('Rhox', "0e0869d24c7b2caa"): "bypass",  # 53817
    ('Righteous Valkyrie', "2e696d8f95e2b367"): "lord",  # 54014
    ('Ripjaw Raptor', "cb9ae9f5534a5b47"): "lethal",  # 54144
    ('Ripjaw Raptor', "33726d2565e3ea47"): "batch",  # 54145
    ('Sanctuary Lockdown', "ef4d624d550f278b"): "lord",  # 55908
    ('Scion of the Swarm', "efda42d482f32850"): "gain",  # 56660
    ('Scurrid Colony', "7b7d5c5e1a191367"): "land",  # 56922
    ("Sephara, Sky's Blade", "475fc24baa371f55"): "lord",  # 57678
    ('Seven Dwarves', "376479f91f694c1f"): "duplicate",  # 57882
    ('Shaman en-Kor', "9990a16851576e33"): "trample",  # 58121
    ("Shanna, Sisay's Legacy", "128c6109180887a6"): "ally",  # 58179
    ('Siegehorn Ceratops', "41a361b01ce43154"): "lethal",  # 58999
    ('Siegehorn Ceratops', "33726d2565e3ea47"): "batch",  # 59000
    ('Silverclad Ferocidons', "cb9ae9f5534a5b47"): "lethal",  # 59242
    ('Silverclad Ferocidons', "33726d2565e3ea47"): "batch",  # 59243
    ('Skycat Sovereign', "706770c2a376b2aa"): "ally",  # 59763
    ('Snapping Sailback', "41a361b01ce43154"): "lethal",  # 60430
    ('Snapping Sailback', "33726d2565e3ea47"): "batch",  # 60431
    ('Spirit en-Kor', "9990a16851576e33"): "trample",  # 61767
    ('Spirit of the Spires', "500d84eaee6583ef"): "lord",  # 61786
    ('Sporecrown Thallid', "f9ce2161c80db0c6"): "lord",  # 61985
    ('Sporeweb Weaver', "196e73a6910caf63"): "loss",  # 61990
    ('Squirrel Mob', "efdb52d705e043c3"): "ally",  # 62179
    ('Stingerback Terror', "dfd13ebabf805cdb"): "draw",  # 62737
    ('Strong, the Brutish Thespian', "8d5a16b5edb4f52a"): "lethal",  # 63395
    ('Strong, the Brutish Thespian', "1d2560492f79486f"): "batch",  # 63396
    ('Stuffy Doll', "80806ce3bfa6e8a9"): "loss",  # 63504
    ('Sun-Crowned Hunters', "4f6ada007acc82dd"): "loss",  # 64013
    ('Sun-Crowned Hunters', "41a361b01ce43154"): "lethal",  # 64014
    ('Sun-Crowned Hunters', "33726d2565e3ea47"): "batch",  # 64015
    ('Supreme Phantom', "46db5007b522f7b8"): "lord",  # 64251
    ('Sylvan Advocate', "695151322ee5dcee"): "land",  # 64770
    ('Tempered Steel', "f7a0ab990e30c0e6"): "lord",  # 65750
    ('Tendershoot Dryad', "eb7d8daec0e6a6da"): "lord",  # 65991
    ('The Destined White Mage', "f2278338156db1c1"): "gain",  # 66740
    ('The Walls of Ba Sing Se', "d07027a307106d6f"): "lord",  # 67605
    ('Thelonite Hermit', "e1747480a4ec3d34"): "lord",  # 67699
    ('Thirsting Bloodlord', "cd31ef0a0159acb5"): "lord",  # 67838
    ('Thorn Elemental', "0e0869d24c7b2caa"): "bypass",  # 67868
    ('Thresher Lizard', "f610bb22e432a90f"): "draw",  # 68187
    ('Timberpack Wolf', "5c57c26cdc1033a7"): "duplicate",  # 68626
    ('Tishana, Voice of Thunder', "ee341474b494d65d"): "hand",  # 68753
    ('Titanbones, Towering Heart', "8cbf19201b147c2d"): "gain",  # 68771
    ('Tornado Elemental', "0e0869d24c7b2caa"): "bypass",  # 69218
    ('Trapjaw Tyrant', "41a361b01ce43154"): "lethal",  # 69531
    ('Trapjaw Tyrant', "33726d2565e3ea47"): "batch",  # 69532
    ('Trostani Discordant', "fa5832cc3f50808a"): "lord",  # 69896
    ('Truefire Captain', "bafe9e9c31f16dd2"): "loss",  # 69973
    ('Twinblade Paladin', "06f1ff8e89ec0e71"): "gain",  # 70285
    ('Tymaret, Chosen from Death', "3ea22a3544256bc1"): "devotion",  # 70486
    ('Unflinching Hortimancer', "cb3d7dc9ce729203"): "gain",  # 71361
    ('Valiant Knight', "fa1a7f0dca123fb9"): "lord",  # 72001
    ("Vanquisher's Banner", "21ed6e2011d189ca"): "lord",  # 72180
    ('Vigilant Sentry', "eeec2ef43da1afaa"): "grave",  # 72982
    ("Vivien's Crocodile", "d0e0bbd69f242db7"): "walker",  # 73430
    ('Voice of the Blessed', "1a4e21fd6b2e7a14"): "gain",  # 73553
    ('Warrior en-Kor', "9990a16851576e33"): "trample",  # 74359
    ('Werebear', "67480221a3cd8609"): "grave",  # 74823
    ('Windswift Slice', "118adb508460b1f9"): "excess",  # 75440
    ('Wintermoor Commander', "ebc276dca6296771"): "ally",  # 75547
    ('Wolf Pack', "0e0869d24c7b2caa"): "bypass",  # 75778
    ('Wrathful Raptors', "092126be62da65e0"): "lethal",  # 76063
    ('Wrathful Raptors', "66ae745001e59a81"): "batch",  # 76064
}


def select(row, card):
    text = " ".join(row["comment"].split())
    return _CASES.get((row["card"], sha256(text.encode()).hexdigest()[:16]))
