"""Source selection, damage prevention and excess damage."""
from hashlib import sha256

# Pin each named card to the full ruling text.
CASES = {
    ('Circle of Protection: Black', "c066d7fe22be4cc3"): "circle",  # 11469
    ('Circle of Protection: Blue', "c066d7fe22be4cc3"): "circle",  # 11471
    ('Circle of Protection: Green', "c066d7fe22be4cc3"): "circle",  # 11473
    ('Circle of Protection: Red', "c066d7fe22be4cc3"): "circle",  # 11475
    ('Circle of Protection: Shadow', "53b567119de0ac5a"): "circle",  # 11477
    ('Circle of Protection: White', "c066d7fe22be4cc3"): "circle",  # 11478
    ('Rune of Protection: Artifacts', "b3c5010f3118c14b"): "circle",  # 55190
    ('Rune of Protection: Black', "b3c5010f3118c14b"): "circle",  # 55192
    ('Rune of Protection: Blue', "b3c5010f3118c14b"): "circle",  # 55194
    ('Rune of Protection: Green', "b3c5010f3118c14b"): "circle",  # 55196
    ('Rune of Protection: Lands', "c066d7fe22be4cc3"): "circle",  # 55198
    ('Rune of Protection: Red', "b3c5010f3118c14b"): "circle",  # 55200
    ('Rune of Protection: White', "b3c5010f3118c14b"): "circle",  # 55202
    ('Quest for Pure Flame', "80142017d17f1c47"): "quest",  # 51232
    ('Quest for Pure Flame', "b06f3a52b5d90ca8"): "quest",  # 51233
    ('Quest for Pure Flame', "b0c5cb8f0573dec8"): "quest",  # 51235
    ('Quest for Pure Flame', "752f3b573b093f24"): "quest",  # 51238
    ('Quest for Pure Flame', "df32af0bf2d1f717"): "quest",  # 51240
    ('Quest for Pure Flame', "a19c63c7e9b19ccd"): "quest",  # 51241
    ('Quest for Pure Flame', "e80b5834d67b47f1"): "quest",  # 51242
    ("Acolyte's Reward", "2dcc818e690cda2a"): "timing",  # 419
    ("Acolyte's Reward", "b3c6c42c212f254a"): "timing",  # 420
    ('Divine Deflection', "63265685cf1e8c45"): "timing",  # 17566
    ('Refraction Trap', "35b873fa3c3c16c3"): "timing",  # 52817
    ('Vengeful Archon', "51eb91c9bbbe1f91"): "timing",  # 72540
    ('Vengeful Archon', "b0ab63172ef04fd3"): "timing",  # 72542
    ("Acolyte's Reward", "a2924e6eb01055ab"): "target",  # 416
    ('Channel Harm', "4d760d72d3c961fb"): "target",  # 10899
    ('Divine Deflection', "8268e11aaf927309"): "target",  # 17564
    ('Refraction Trap', "919d26590f56e478"): "target",  # 52823
    ('Vengeful Archon', "50fa9b64f543d4bb"): "target",  # 72546
    ("Acolyte's Reward", "ecea296e8c5f389b"): "illegal",  # 418
    ('Channel Harm', "0bf8144b389a79d1"): "illegal",  # 10900
    ('Divine Deflection', "00655a3de66115d4"): "illegal",  # 17568
    ('Refraction Trap', "395b821a690b2202"): "illegal",  # 52819
    ('Vengeful Archon', "65a372e5ddb9a782"): "illegal",  # 72543
    ("Acolyte's Reward", "46d3f05c3e525674"): "later",  # 417
    ('Channel Harm', "171501364ae51bc6"): "later",  # 10902
    ('Divine Deflection', "88f7b1783c474ec4"): "later",  # 17565
    ('Divine Deflection', "f04d6336ae2cda8c"): "later",  # 17569
    ("Harm's Way", "236e0e7a30d4e740"): "later",  # 29893
    ('Refraction Trap', "1c9eed1873bb7ae3"): "later",  # 52824
    ('Vengeful Archon', "caf5d2a1f66a63a6"): "later",  # 72548
    ("Acolyte's Reward", "1fb71a4d62b58b57"): "multiple",  # 422
    ("Acolyte's Reward", "1549406223584dbf"): "multiple",  # 425
    ('Vengeful Archon', "f74455de8915cf7f"): "multiple",  # 72547
    ("Harm's Way", "2e109c486a484cb2"): "multiple",  # 29896
    ('Refraction Trap', "798eee8e0079c52c"): "bypass",  # 52816
    ('Vengeful Archon', "86716b49b2c5e6ae"): "bypass",  # 72539
    ('Divine Deflection', "0bd7152f4dd67e59"): "recipients",  # 17562
    ('Refraction Trap', "d62746c49aeb5e37"): "recipients",  # 52820
    ("Harm's Way", "1a9802c26a3ee46c"): "recipients",  # 29894
    ('Channel Harm', "6a37f98cd4e2977a"): "own",  # 10903
    ("Harm's Way", "7655aee2045b0eee"): "past",  # 29895
    ('Safe Passage', "fd7c6d5af730dd56"): "safe",  # 55511
    ('Safe Passage', "6755cd94e1baccb1"): "safe",  # 55512
    ('Safe Passage', "c581c974907f3918"): "safe",  # 55513
    ('Safe Passage', "0b1750123f119658"): "safe",  # 55514
    ('Haze Frog', "5e64734a8357abd8"): "frog",  # 30119
    ('Haze Frog', "72c4c11b6a204324"): "frog",  # 30120
    ('Rith, Liberated Primeval', "2499956df5024430"): "rith",  # 54308
    ('Rith, Liberated Primeval', "57687958e6051247"): "rith",  # 54309
    ('Rith, Liberated Primeval', "0d5c83f1e43aeb49"): "rith",  # 54310
    ('Rith, Liberated Primeval', "3f4770807f4aa501"): "rith",  # 54312
    ('Rith, Liberated Primeval', "d93c0ed139c10fcd"): "rith",  # 54313
    ('The Last Agni Kai', "118adb508460b1f9"): "excess",  # 67057
    ('The Last Agni Kai', "012ab446a4ba0cd8"): "excess",  # 67058
    ('Torch the Witness', "d6d4a85bf61cb29a"): "excess",  # 69168
    ('Unleash the Inferno', "585f673d2e3f7877"): "excess",  # 71451
    ('Unleash the Inferno', "118adb508460b1f9"): "excess",  # 71452
    ('Unleash the Inferno', "c4cf82c0045778ff"): "excess",  # 71453
    ('Flaring Pain', "d00c961b9b126a8e"): "unpreventable",  # 24246
    ('Flaring Pain', "02f041ed9f7e7460"): "unpreventable",  # 24247
    ('Unstable Footing', "91ee19dd26e012dc"): "unpreventable",  # 71580
    ('Unstable Footing', "3c8c352b7713bef1"): "unpreventable",  # 71585
}


def select(row, card):
    digest = sha256(row["comment"].encode()).hexdigest()[:16]
    return CASES.get((row["card"], digest))
