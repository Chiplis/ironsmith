"""Life history, lifelink, loss, gain prohibitions and damage."""
from hashlib import sha256

# Exact card and full ruling digest.
CASES = {
    ('Aerith, Last Ancient', "fc2c24f4a94bb9e7"): "gain1",  # 734
    ('Bre of Clan Stoutarm', "3b217ed1584fd7e6"): "gain1",  # 8362
    ('Crested Sunmare', "6e091f14cc7b4198"): "gain1",  # 14009
    ('Crested Sunmare', "1d253c23919f86bc"): "gain1",  # 14010
    ('Eccentric Pestfinder // Turn Stones', "c1eae2d5c28c0636"): "gain1",  # 19373
    ('Enlightened Confidant', "41339e7bb9beba29"): "gain1",  # 20857
    ("Moseo, Vein's New Dean", "fcec0e842ef574bc"): "gain1",  # 43698
    ('Ob Nixilis, the Ascended', "4df05e2afe45a0bf"): "gain1",  # 46169
    ('Ragost, Deft Gastronaut', "4b02b6ba7a81eac5"): "gain1",  # 51610
    ('Witch of the Moors', "3bfc60470c0a653e"): "gain1",  # 75621
    ('Griffin Aerie', "ea2458cb85604c91"): "gain3",  # 28765
    ('Gwaihir, Greatest of the Eagles', "2453ca91e904c8a3"): "gain3",  # 29425
    ('Indulging Patrician', "b327cb78296bb44c"): "gain3",  # 32895
    ('Lone Rider // It That Rides as One', "d16c2330b1e6cfc2"): "gain3",  # 39453
    ('Lone Rider // It That Rides as One', "ed9533573650ad15"): "gain3",  # 39454
    ('Panicked Bystander // Cackling Culprit', "b505f80de29567e3"): "gain3",  # 47886
    ('Silversmote Ghoul', "dda31180a561db30"): "gain3",  # 59295
    ('The Gaffer', "3bf9c186cde164fc"): "gain3",  # 66983
    ('Angelic Accord', "56639f714bb4db89"): "gain4",  # 2371
    ('Syndicate Heavy', "0905ab603f604d5e"): "gain4",  # 64867
    ('Valkyrie Harbinger', "fa252d8e457b35c6"): "gain4",  # 72030
    ('Lunar Convocation', "d0864a31161c5ef5"): "both",  # 39937
    ('Star Charter', "15f6615884432da7"): "both",  # 62329
    ('Starlit Soothsayer', "690d0e6abf109a73"): "both",  # 62391
    ('Starseer Mentor', "70ebe8c6b96047a5"): "both",  # 62431
    ('Bloodchief Ascension', "84261d74ef478c3b"): "loss",  # 7198
    ('Knight of the Ebon Legion', "e324fd05d334fc62"): "loss",  # 37211
    ('Luminarch Ascension', "a348915f1afd9c72"): "loss",  # 39918
    ('Savage Gorger', "e992fb81a1bf0c6b"): "loss",  # 56342
    ('Stromkirk Bloodthief', "dbdda9eb20543145"): "loss",  # 63377
    ("Y'shtola, Night's Blessed", "0742c01e42e5a20b"): "loss",  # 76280
    ('Haliya, Guided by Light', "53e7b20dbd1d9009"): "late",  # 29626
    ('Ludevic, Necro-Alchemist', "c0ace78b4b2935cf"): "late",  # 39841
    ('Ludevic, Necro-Alchemist', "dc6ec0d89a3fe7fa"): "late",  # 39844
    ('Tragedy Feaster', "a7c8c74bc0998dea"): "late",  # 69349
    ('Arrogant Outlaw', "6f722848e8ab19da"): "enters",  # 3612
    ('Bat Whisperer', "2e984cf45f942c94"): "enters",  # 5487
    ('Bloodtithe Collector', "c4572dd290147a60"): "enters",  # 7355
    ('Courier Bat', "e4ec1c52a1d6775b"): "enters",  # 13589
    ('Famished Foragers', "23a90cd2a00da822"): "enters",  # 22679
    ('Flamecache Gecko', "bba012b889a0f7a5"): "enters",  # 24121
    ('Voldaren Ambusher', "0b1d325378a5824a"): "enters",  # 73740
    ('Cindering Cutthroat', "17806522dc4e8dd8"): "counters",  # 11452
    ('Frilled Sparkshooter', "9ef5be1f1834a111"): "counters",  # 25132
    ('Gev, Scaled Scorch', "01a2294e495dc6a9"): "counters",  # 26354
    ('Mounted Dreadknight', "f305b94c819d0d99"): "counters",  # 43759
    ('Vampire Socialite', "998323e89bcf955b"): "counters",  # 72087
    ('Voracious Wurm', "01cc84d341190d50"): "counters",  # 73868
    ('Blossoming Bogbeast', "0d4540e2ab09642d"): "scale",  # 7421
    ('Essence Pulse', "551025cda9d1b340"): "scale",  # 21413
    ('Fortifying Draught', "1a436ff454dde86a"): "scale",  # 24899
    ('Germinate Recruits', "63cf0c7bc840b248"): "scale",  # 26312
    ("Nightmare's Thirst", "b4fd3a659f3c2178"): "scale",  # 45287
    ('Pestilent Cauldron // Restorative Burst', "c1594839b0bf129c"): "scale",  # 48573
    ('Essence Channeler', "bde2b94e375fd2aa"): "static",  # 21391
    ('Greven, Predator Captain', "7ce2c2fede0a8571"): "static",  # 28753
    ('Tainted Sigil', "740da726fb87e90e"): "sigil",  # 65093
    ('Tainted Sigil', "1374172f9e99954f"): "sigil",  # 65094
    ('Tainted Sigil', "6c2b4c979354fb63"): "sigil",  # 65095
    ('Wound Reflection', "06a3555d0062fca2"): "wound",  # 76039
    ('Wound Reflection', "fd4c15691dd2d014"): "wound",  # 76040
    ('Wound Reflection', "4cb0f036608d7f6e"): "wound",  # 76041
    ('Wound Reflection', "caf47f867558a921"): "wound",  # 76042
    ('Everlasting Torment', "d9092136924bb145"): "prevent",  # 21707
    ('Forsaken Wastes', "6035ddde8c9530c1"): "prevent",  # 24886
    ('Giant Cindermaw', "13d40b237264c89d"): "prevent",  # 26596
    ('Grievous Wound', "c506c46e945eeb73"): "prevent",  # 28763
    ('Gríma Wormtongue', "e64d56ee86d88011"): "prevent",  # 29133
    ('Havoc Festival', "e177fdbe735265c4"): "prevent",  # 30102
    ('Leyline of Punishment', "20efed1afc9ecc50"): "prevent",  # 38573
    ('Mornsong Aria', "ba20d817ec863ad6"): "prevent",  # 43663
    ('Rampaging Ferocidon', "32117e04b5f616f2"): "prevent",  # 51893
    ('Skullcrack', "8b32ef4762fc0610"): "prevent",  # 59719
    ('Sunspine Lynx', "def572861a19b89f"): "prevent",  # 64185
    ('The Lord of Pain', "73da3b23a0be580e"): "prevent",  # 67107
    ('Tibalt, Rakish Instigator', "bb7c658af31dd660"): "prevent",  # 68484
    ('Witch Hunt', "d8004e5115edbc88"): "prevent",  # 75614
    ('Everlasting Torment', "6b7e432ec4a00d2f"): "partial",  # 21709
    ('Giant Cindermaw', "29057de71d35bfb4"): "partial",  # 26597
    ('Grievous Wound', "bac74267dd215c7a"): "partial",  # 28764
    ('Gríma Wormtongue', "448265920c633bb9"): "partial",  # 29138
    ('Havoc Festival', "9c9b63314ae18304"): "partial",  # 30104
    ('Leyline of Punishment', "6b7e432ec4a00d2f"): "partial",  # 38574
    ('Mornsong Aria', "5d03cb52832d5d49"): "partial",  # 43664
    ('Skullcrack', "f1bd1147c850a92b"): "partial",  # 59721
    ('Sunspine Lynx', "ee42eb398a51daf8"): "partial",  # 64187
    ('The Lord of Pain', "c9b2204b59ab9d72"): "partial",  # 67108
    ('Tibalt, Rakish Instigator', "8094d646242e29f6"): "partial",  # 68485
    ('Witch Hunt', "9c9b63314ae18304"): "partial",  # 75616
    ('Everlasting Torment', "b84a2b9a200094af"): "words",  # 21704
    ('Forsaken Wastes', "b84a2b9a200094af"): "words",  # 24883
    ('Leyline of Punishment', "b84a2b9a200094af"): "words",  # 38568
    ('Everlasting Torment', "90f23e28ced6b9b6"): "lich",  # 21705
    ('Forsaken Wastes', "90f23e28ced6b9b6"): "lich",  # 24884
    ('Havoc Festival', "6f6da5a71340ab0b"): "lich",  # 30101
    ('Leyline of Punishment', "90f23e28ced6b9b6"): "lich",  # 38570
    ('Skullcrack', "0e0887b839b50541"): "lich",  # 59718
    ('Witch Hunt', "0c32c2052d7c85dc"): "lich",  # 75613
    ('Everlasting Torment', "758ef250dbe6bd24"): "cost",  # 21706
    ('Forsaken Wastes', "758ef250dbe6bd24"): "cost",  # 24885
    ('Leyline of Punishment', "758ef250dbe6bd24"): "cost",  # 38571
    ('Quakebringer', "8a3c6365f99e4879"): "prior",  # 51120
    ('Roiling Vortex', "0eeda635c4ae4023"): "prior",  # 54704
    ("Alhammarret's Archive", "d564b321484f955d"): "double",  # 1570
    ('Havoc Festival', "c0480347e112d4e1"): "double",  # 30105
    ('Eternity Vessel', "138f03f80cddc3ba"): "life",  # 21524
    ('Eternity Vessel', "2a3e3ddfb24e4bd5"): "life",  # 21525
    ('Invincible Hymn', "6134069e20fbef04"): "life",  # 34296
    ('Invincible Hymn', "1685df2dc14c351c"): "life",  # 34297
    ('Loxodon Lifechanter', "89ba4ac47e46da77"): "life",  # 39755
    ('Loxodon Lifechanter', "91bf5c05111981c2"): "life",  # 39756
    ('Loxodon Lifechanter', "24c479a42fda2f19"): "life",  # 39758
    ('Loxodon Lifechanter', "f141cc91bde3ffe3"): "life",  # 39759
    ('Angel of Vitality', "11dc461f061ca612"): "threshold",  # 2325
    ('Angel of Vitality', "1e74984cfc97db33"): "threshold",  # 2330
    ('Anya, Merciless Angel', "fc6ebc0678b016cb"): "threshold",  # 2626
    ('Anya, Merciless Angel', "0628725eede03560"): "threshold",  # 2627
    ('Anya, Merciless Angel', "297477a4c19de54f"): "threshold",  # 2628
    ('Bane, Lord of Darkness', "e6cd2ce19eeb3bc4"): "threshold",  # 5088
    ('Bhaal, Lord of Murder', "685b4030c444ae64"): "threshold",  # 6221
    ('Myrkul, Lord of Bones', "3c93f53eb356a561"): "threshold",  # 44163
    ('Elderscale Wurm', "d3c3543bc0c6316f"): "floor",  # 19694
    ('Elderscale Wurm', "68e8722be7cb473e"): "floor",  # 19695
    ('Elderscale Wurm', "71f9e76915ddcbfc"): "floor",  # 19696
    ('Elderscale Wurm', "df51ae4959237ffe"): "floor",  # 19697
    ('Worship', "587b2a2d726cf6f7"): "floor",  # 76013
    ('Worship', "227b4346361fcc2f"): "floor",  # 76014
    ('Cult Healer', "ee1e24df3cead44e"): "lifelink",  # 14501
    ('Dashing Bloodsucker', "ee1e24df3cead44e"): "lifelink",  # 15470
    ('Indelicate Healer', "93b9ae70208f3d26"): "lifelink",  # 32835
    ('Lantern Scout', "91dd7571add07abb"): "lifelink",  # 37991
    ('Orzhov Keyrune', "541922ef2598fb88"): "lifelink",  # 47298
    ('Seeker of the Way', "ee1e24df3cead44e"): "lifelink",  # 57385
    ("Sentinel's Mark", "ee1e24df3cead44e"): "lifelink",  # 57660
    ('Shambling Vent', "0cd781b1a049ef00"): "lifelink",  # 58159
    ('Stonehorn Chanter', "36ef375695c5773e"): "lifelink",  # 62922
    ('Sunmane Pegasus', "5e6165d1fd251016"): "lifelink",  # 64138
    ('Unflinching Courage', "ee1e24df3cead44e"): "lifelink",  # 71360
    ('Celestial Mantle', "03fa77dda6329e0f"): "mantle",  # 10443
    ('Celestial Mantle', "a5e35d98459d1000"): "mantle",  # 10444
    ('Celestial Mantle', "e6059d582f1a93c8"): "mantle",  # 10445
    ('Magmatic Galleon', "118adb508460b1f9"): "excess",  # 40319
    ('Razor Rings', "118adb508460b1f9"): "excess",  # 52329
    ("Toralf, God of Fury // Toralf's Hammer", "209a750314787e7f"): "excess",  # 69144
    ('Windswift Slice', "4b4da686b12b4bfa"): "excess",  # 75439
    ('Bloodthirsty Conqueror', "b5485b05e5838107"): "simultaneous",  # 7351
    ('Exquisite Blood', "a20adfad4daa6dfb"): "simultaneous",  # 22164
}


def select(row, card):
    digest = sha256(row["comment"].encode()).hexdigest()[:16]
    return CASES.get((row["card"], digest))
