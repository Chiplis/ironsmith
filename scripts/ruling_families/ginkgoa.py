"""Flesh through Fortunate Few, guarded by card and ruling text."""
from hashlib import sha256

CASES = {
    ('Flesh // Blood', "c1130cc989d23032"): "flesh",  # 24384
    ('Flesh Allergy', "b08b7ff54f7e7415"): "flesh",  # 24394
    ('Fleshpulper Giant', "a5c0b0c1575d668a"): "flesh",  # 24402
    ('Fleshwrither', "35dc7a54d41633a6"): "flesh",  # 24403
    ('Flickering Ward', "2209875a4744fa17"): "ward",  # 24423
    ('Flowering Field', "99877be0f3b26651"): "ward",  # 24539
    ('Flutterfox', "7fbbf58f8b9ae817"): "ward",  # 24563
    ('Flood of Tears', "6c3b5e241f7e0060"): "flood",  # 24464
    ('Flood of Tears', "13d06787bb3ac23a"): "flood",  # 24465
    ('Floodgate', "4676008df40cf107"): "flood",  # 24468
    ('Floodtide Serpent', "df87737e26a31a95"): "flood",  # 24472
    ('Florian, Voldaren Scion', "a719a6292c11910e"): "flood",  # 24478
    ('Florian, Voldaren Scion', "97098f491200fab1"): "flood",  # 24479
    ('Flowerfoot Swordmaster', "6109989378189fe7"): "flower",  # 24534
    ('Flowering Lumberknot', "5db16596956b802c"): "flower",  # 24540
    ('Flowstone Hellion', "c150f04a1d60dfff"): "flower",  # 24545
    ('Flunk', "15884d64bf8d2176"): "flower",  # 24552
    ('Flurry of Wings', "b3bfea39a537c7e4"): "flurry",  # 24555
    ('Flurry of Wings', "e848a2f8afc530e7"): "flurry",  # 24556
    ('Flux', "85cedc26e302a0ec"): "flurry",  # 24564
    ('Flux', "d5ea9bb10adfb5fb"): "flurry",  # 24565
    ('Focus Fire', "bed25fb3f88a57cc"): "flurry",  # 24587
    ('Focus Fire', "2d94ad69a5984610"): "flurry",  # 24588
    ('Foggy Swamp Visions', "31cb96379a6d0b7a"): "copies",  # 24610
    ('For the Common Good', "1350ed1ce0e480fd"): "copies",  # 24673
    ('For the Common Good', "b74d50f45f07a3c8"): "copies",  # 24674
    ('For the Common Good', "548744f003ad7c7b"): "copies",  # 24675
    ('Food Chain', "ca902139fe2ab7a9"): "mana",  # 24649
    ('Food Chain', "07df5b705677924b"): "mana",  # 24650
    ('Forbidding Spirit', "7cda65bccab3f288"): "force",  # 24699
    ('Forbidding Spirit', "0ee70ef5858b8905"): "force",  # 24700
    ('Force Bubble', "843f43bf03e5c02f"): "force",  # 24707
    ('Force Bubble', "a446101461760954"): "force",  # 24708
    ('Force of Despair', "b7f2f1f82e8047a4"): "force",  # 24711
    ('Forced Fruition', "33ec5a69e2863d55"): "force",  # 24716
    ('Forcefield', "d204faa8c73f511d"): "force",  # 24718
    ('Foreboding Statue // Forsaken Thresher', "d1c4a849e402de66"): "forge",  # 24743
    ('Forethought Amulet', "d04fb73f2bb9b958"): "forge",  # 24773
    ('Forge Anew', "8276e64411b90821"): "forge",  # 24777
    ('Forgestoker Dragon', "7eaaeb54cdaca6ab"): "forge",  # 24792
    ('Forgotten Ancient', "504abb8edd8572b8"): "forgot",  # 24802
    ('Forgotten Lore', "84285d60e150a182"): "forgot",  # 24806
    ('Foriysian Totem', "0841ecb0bfe5f65b"): "forgot",  # 24811
    ('Forked-Branch Garami', "7ca35e925b291cda"): "forgot",  # 24830
    ('Forsaken Monument', "dbd5a4eda7894cce"): "forgot",  # 24879
    ('Fortify', "f043e5fe3d88fabf"): "forgot",  # 24898
    ('Fortunate Few', "c01e8ab9aa574aaf"): "few",  # 24906
    ('Fortunate Few', "b29c694d1ca6847a"): "few",  # 24909
}


def select(row, card):
    digest = sha256(row["comment"].encode()).hexdigest()[:16]
    return CASES.get((row["card"], digest))
