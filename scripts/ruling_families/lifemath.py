"""Life payments, doubling, rounding, and changes to specified life totals."""
from hashlib import sha256

CASES = {
    ('Plague of Vermin', "4dd21a52a398a510"): "vermin",  # 49303
    ('Plague of Vermin', "796985c2b49f8c20"): "vermin",  # 49304
    ('Plague of Vermin', "3f798a6eac8314be"): "vermin",  # 49305
    ('Plague of Vermin', "353aa51841fd9eaf"): "vermin",  # 49306
    ('Plague of Vermin', "eed947e2e2dcab73"): "vermin",  # 49307
    ('Killing Wave', "a2e540bfcf4239e4"): "wave",  # 36761
    ('Killing Wave', "0cd9985a5cd7c0f2"): "wave",  # 36762
    ('Killing Wave', "5840b63c10106e71"): "wave",  # 36763
    ('Killing Wave', "eccbd626100981b7"): "wave",  # 36764
    ('Ashiok, Wicked Manipulator', "1a49b3101be41982"): "pay",  # 3847
    ('Ashiok, Wicked Manipulator', "bfc571e89bfd1045"): "pay",  # 3848
    ('Ashiok, Wicked Manipulator', "99b9944d91e6be45"): "pay",  # 3849
    ('Angel of Jubilation', "d240d423d41e4562"): "pay",  # 2293
    ("Karn's Sylex", "74d14a2010e3f684"): "pay",  # 36039
    ('Yasharn, Implacable Earth', "d240d423d41e4562"): "pay",  # 76315
    ('Font of Agonies', "266d05646e06f44c"): "pay",  # 24645
    ('Font of Agonies', "6fa9b11f9a3b4e0c"): "pay",  # 24646
    ('Vilis, Broker of Blood', "5e22c6eeec658f51"): "pay",  # 73038
    ('Vilis, Broker of Blood', "9b960208737697ea"): "pay",  # 73039
    ('Vengeful Warchief', "fb38705798e3fe91"): "pay",  # 72588
    ('Bond of Agony', "f731803115b58bd7"): "cast",  # 7718
    ('Bond of Agony', "f6a7f21f833e2209"): "cast",  # 7719
    ('Bond of Agony', "deb63dd1c08b808b"): "cast",  # 7720
    ('Hatred', "f85230fc9225e732"): "cast",  # 30035
    ('Withering Boon', "63091028cf572ee8"): "cast",  # 75685
    ('Foul Imp', "fe721c82f9fb8d02"): "cast",  # 24960
    ('Serpent Warrior', "a30b148c3dbebaf4"): "cast",  # 57761
    ('Minion of the Wastes', "8cb029bf2c5c0b47"): "enter",  # 42410
    ('Nameless Race', "65b0df7b3f4342fd"): "enter",  # 44467
    ('Nameless Race', "be2be6f516c1e36f"): "enter",  # 44468
    ('Phyrexian Processor', "ddf52997641531b7"): "enter",  # 48937
    ('Vizkopa Confessor', "3bbf36e20aa7e7c4"): "enter",  # 73507
    ('Vizkopa Confessor', "3c200448379532ae"): "enter",  # 73508
    ('Fraying Omnipotence', "5f1c232dd1ce05f1"): "halve",  # 25062
    ('Pox', "9c98e22e103b2d48"): "halve",  # 49815
    ('Grievous Wound', "2b2d7aa6991b256c"): "halve",  # 28761
    ('Infernal Contract', "463dd01b17c469d7"): "halve",  # 32945
    ('Ebonblade Reaper', "463dd01b17c469d7"): "halve",  # 19336
    ("Alhammarret's Archive", "9590537a943e9059"): "multiply",  # 1571
    ('Rhox Faithmender', "864295f3b6f91a49"): "multiply",  # 53824
    ('Rhox Faithmender', "da325bfbd554e739"): "multiply",  # 53825
    ('The Wind Crystal', "31f7c9aaa8fe8e19"): "multiply",  # 67653
    ('The Wind Crystal', "7497b7e68aa4931c"): "multiply",  # 67655
    ('Plague Drone', "b07a2ebd5841ab6a"): "multiply",  # 49276
    ('Rain of Gore', "aa131e110d4d1208"): "multiply",  # 51657
    ('Bloodletter of Aclazotz', "1aaa09fd05fc219a"): "multiply",  # 7267
    ('Rampaging Ferocidon', "8eb13c67176955e7"): "multiply",  # 51896
    ('Magister Sphinx', "f22b9c08ef1a7af2"): "set",  # 40263
    ("Oketra's Last Mercy", "44bd6a65fff2d103"): "set",  # 46547
    ('Resolute Archangel', "6c478dddb61e1e66"): "set",  # 53354
    ('Torgaar, Famine Incarnate', "83ba2799666d459b"): "set",  # 69180
    ('Touch of the Eternal', "994c82a7b085cce3"): "set",  # 69253
    ('Vraska, Relic Seeker', "f15727685d545eeb"): "set",  # 73916
    ('Long Rest', "6715bb3616f91dbb"): "set",  # 39472
    ('Congregate', "2b141d6a5b6457a0"): "gain",  # 12812
    ('Cosmos Elixir', "182ea3b3787605a2"): "gain",  # 13501
    ('Convalescence', "11a0eba43b772ab6"): "gain",  # 13187
    ('Sanguine Sacrament', "4073f684d88f4ce4"): "gain",  # 56025
    ('Righteous Confluence', "a9a356db83a0ae2d"): "gain",  # 54010
    ("Arguel's Blood Fast // Temple of Aclazotz", "0f54ee167977a990"): "gain",  # 3422
    ("Death's Shadow", "9cc3acf77fec517a"): "limit",  # 15893
    ('Roiling Horror', "a35ece8f4d18cc14"): "limit",  # 54684
    ('Bitterblossom', "43a1994f94108f24"): "limit",  # 6511
    ("Hidetsugu's Second Rite", "ea594c481578bb0a"): "limit",  # 31024
    ('Tainted Sigil', "fe0f57d25dc9839e"): "limit",  # 65092
    ('Stargaze', "587ef01794245160"): "limit",  # 62386
}


def select(row, card):
    digest = sha256(row["comment"].encode()).hexdigest()[:16]
    return CASES.get((row["card"], digest))
