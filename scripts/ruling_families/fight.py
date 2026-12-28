"""Named fight and bite resolution tests, keyed by card and exact ruling text.
Edited comments do not inherit old evidence. Ordinals identify the December snapshot.
"""
from hashlib import sha256


_CASES = {
    ('Ambuscade', "68ecbf64d566ba88"): "pair",  # 1949
    ('Ancient Animus', "31f73fa62d594c42"): "pair",  # 2179
    ('Ancient Animus', "f1fb0ed6ec3e484a"): "pair",  # 2180
    ('Ancient Animus', "180a19325e75bc6f"): "pair",  # 2181
    ('Ancient Animus', "d08cafcf17aa3075"): "require",  # 2182
    ('Ancient Lumberknot', "ba0c405853c167c4"): "power",  # 2218
    ('Arcades, the Strategist', "e366898ac7901be0"): "power",  # 2919
    ('Assault Formation', "12fb078bb897fd4a"): "power",  # 3956
    ('Assert Perfection', "0c3a90dd7eec031d"): "pair",  # 3991
    ('Beastie Beatdown', "657520577a6cf11c"): "pair",  # 5781
    ('Beastie Beatdown', "94d30a47b9f0279c"): "require",  # 5782
    ('Bedrock Tortoise', "4a46418d36479ab1"): "power",  # 5841
    ('Belligerent Brontodon', "955e3b0e67db64b4"): "power",  # 5903
    ('Betrayal at the Vault', "36ac4f738a197cc4"): "pair",  # 6202
    ('Betrayal at the Vault', "785305a4a80425ef"): "pair",  # 6203
    ('Bite Down on Crime', "1d24954c7cc47474"): "pair",  # 6464
    ('Blizzard Brawl', "923f26ed7866e422"): "pair",  # 6995
    ('Blizzard Brawl', "4abc7cd69bcf4834"): "pair",  # 6996
    ('Blizzard Brawl', "978b63e05cd330a5"): "pair",  # 6997
    ('Blizzard Brawl', "f470a06d71b954d8"): "require",  # 7003
    ('Bridgeworks Battle // Tanglespan Bridgeworks', "88f7fb76c83ace5b"): "pair",  # 8520
    ('Bridgeworks Battle // Tanglespan Bridgeworks', "c2123a5262769224"): "pair",  # 8521
    ('Bridgeworks Battle // Tanglespan Bridgeworks', "941a4e6b88050509"): "optional",  # 8524
    ('Chocobo Kick', "c26f211477a3fc43"): "pair",  # 11274
    ('Clear Shot', "cc4a331bb2f2f403"): "require",  # 11717
    ("Domri's Ambush", "8b78dad6f3e09b60"): "pair",  # 17819
    ("Domri's Ambush", "b6dddb9531b8b75c"): "pair",  # 17820
    ("Domri's Ambush", "a5cb2fd9177c9fa5"): "require",  # 17821
    ('Doran, the Siege Tower', "83d490eff36f509b"): "power",  # 17944
    ('Duel for Dominance', "8dba4656288e6b19"): "pair",  # 18837
    ('Epic Confrontation', "2b1ae016a5c52a61"): "pair",  # 21061
    ('Epic Confrontation', "ce31c36bbda27553"): "require",  # 21062
    ('Epic Confrontation', "2b1ae016a5c52a61"): "pair",  # 21063
    ('Epic Confrontation', "ce31c36bbda27553"): "require",  # 21064
    ('Fall of the Hammer', "8c5af2d7b4e85f97"): "pair",  # 22591
    ('Felling Blow', "68e16a35171c64ac"): "pair",  # 23310
    ('Felling Blow', "94b3579ce1b727a9"): "require",  # 23311
    ('Felothar the Steadfast', "57c544aa87990771"): "power",  # 23319
    ('Flesh // Blood', "6d8fc5fb29f0a2bc"): "pair",  # 24374
    ('Go for Blood', "9c478345283ece43"): "pair",  # 27549
    ('Grim Contest', "9c2706c6dd999f95"): "pair",  # 28786
    ('Heartflame Duelist // Heartflame Slash', "682ff884ca05de55"): "source",  # 30249
    ('High Alert', "ade316ec50255622"): "power",  # 31031
    ('Horrific Assault', "74bd36bbd1b099d1"): "pair",  # 31544
    ("Huatli, the Sun's Heart", "44467e5ae8c4271b"): "power",  # 31711
    ('Hunt the Hunter', "88240e64567c10ff"): "pair",  # 31801
    ('Hunt the Hunter', "2c92df8329699a63"): "require",  # 31802
    ('Hunt the Weak', "0aedadf77eef197b"): "pair",  # 31803
    ('Hunt the Weak', "bea238e487954ef7"): "pair",  # 31804
    ('Hunt the Weak', "0b028434fe54734c"): "require",  # 31805
    ("Hunter's Edge", "cccef42a4da7f079"): "require",  # 31831
    ('Joust', "d0c7a830820dfa24"): "pair",  # 35509
    ('Joust', "8c7c9fcb03333e27"): "pair",  # 35510
    ('Joust', "828a7fc4cfd9cf79"): "pair",  # 35511
    ('Joust', "ada4f188d8e989d4"): "require",  # 35512
    ('Khalni Ambush // Khalni Territory', "9fe0a29200083069"): "pair",  # 36631
    ('Knockout Maneuver', "018de475200ef7f5"): "require",  # 37247
    ('Mage Duel', "f7aa8e6888a0c64e"): "pair",  # 40231
    ('Mage Duel', "4097b2311164cbd9"): "require",  # 40233
    ("Mutant's Prey", "dac2f9a2e956269d"): "pair",  # 44052
    ('Mutiny', "cad2f2999f59094f"): "pair",  # 44073
    ("Nature's Way", "8c237ac376e9e8fa"): "pair",  # 44621
    ("Nature's Way", "2bc213b5f7af0933"): "pair",  # 44622
    ("Nature's Way", "cf32fa5062aacbfe"): "require",  # 44624
    ('Outmuscle', "cf5637c01b85f7b7"): "pair",  # 47443
    ('Outmuscle', "ccc474f7aaf3d715"): "require",  # 47446
    ('Pestilent Spirit', "22cf13a5f3874c43"): "source",  # 48578
    ('Pit Fight', "da5953922aa6a2d4"): "pair",  # 49209
    ('Pit Fight', "409e933110240907"): "same",  # 49210
    ('Pounce', "51aa7fd8b6162e3d"): "pair",  # 49753
    ('Prepare // Fight', "6d9e2774b83b5854"): "pair",  # 49945
    ('Primal Might', "b844e78efa04d9d2"): "pair",  # 50098
    ('Primal Might', "42b2a63699005bb6"): "pair",  # 50099
    ('Primal Might', "f644a78ee3b4cc0e"): "optional",  # 50100
    ('Primal Might', "e7464dfb92865e2c"): "pair",  # 50101
    ('Radiant Scrollwielder', "a6811f9623a53778"): "source",  # 51453
    ('Ram Through', "0d829c03da4774c0"): "pair",  # 51847
    ('Rasaad yn Bashir', "df7b2f72c374dde0"): "power",  # 52074
    ('Reckless Rage', "0112c2353c4dc3af"): "pair",  # 52628
    ('Reckless Rage', "8c9f8f80d093b84f"): "require",  # 52629
    ("Rivals' Duel", "bded793c57585c0e"): "pair",  # 54329
    ('Savage Punch', "99674a00b82120e9"): "pair",  # 56352
    ('Savage Punch', "2e8420ce8da39fa1"): "pair",  # 56354
    ('Savage Punch', "d663eb3da845410f"): "require",  # 56356
    ('Savage Smash', "6f0bd18482a475f0"): "pair",  # 56358
    ('Savage Smash', "ef7d1534a65df103"): "pair",  # 56359
    ('Savage Smash', "3ef388caa593e64c"): "require",  # 56360
    ('Savage Stomp', "29d7709a3871a0b0"): "pair",  # 56361
    ('Savage Stomp', "59505780d7dc51ba"): "pair",  # 56362
    ('Savage Stomp', "1bc15c3fb1f7ca51"): "require",  # 56363
    ('Savage Swipe', "ae543152e93fde55"): "pair",  # 56368
    ('Savage Swipe', "d24dc8c904f42c25"): "pair",  # 56369
    ('Savage Swipe', "f66aca7d449cf573"): "pair",  # 56370
    ('Savage Swipe', "ce8a6aa00e2f63f6"): "require",  # 56371
    ('Signature Slam', "73aac40fd293db13"): "pair",  # 59094
    ('Signature Slam', "5e0ea1ff97ce6fb5"): "pair",  # 59095
    ('Smell Fear', "8ae14a7671713532"): "optional",  # 60245
    ('Soulfire Grand Master', "d19f422c0004a2d0"): "source",  # 61055
    ('Streetwise Negotiator', "cb209702edc16f66"): "power",  # 63235
    ('Struggle for Skemfar', "b169a19a71e2ed24"): "pair",  # 63459
    ('Struggle for Skemfar', "82b7ca5ad7a2503d"): "pair",  # 63460
    ('Struggle for Skemfar', "44c04eb85ad6c525"): "optional",  # 63462
    ('Stump Stomp // Burnwillow Clearing', "ffb0cef9a5e72fd5"): "pair",  # 63509
    ('Swift Kick', "96f66bfc861ba918"): "require",  # 64609
    ('Thrash // Threat', "b5157ce3e358407d"): "pair",  # 68083
    ('Throw from the Saddle', "7d05abb5f25928dc"): "require",  # 68303
    ('Titanic Brawl', "e9f36a125078df9b"): "pair",  # 68798
    ('Undercity Uprising', "3fffc8e06c5bb8e0"): "pair",  # 71147
    ('Undercity Uprising', "afb5a3cf8bbd4d94"): "pair",  # 71148
    ('Wild Instincts', "7d1d06259edf6de9"): "pair",  # 75150
    ('Wild Instincts', "c2676c16856e472e"): "require",  # 75151
    ('Wing Puncture', "b25bcd5fd92bc46e"): "pair",  # 75445
    ('Wolf Strike', "aea48e56aebfb056"): "pair",  # 75779
}


def select(row, card):
    name = row["card"]
    text = " ".join(row["comment"].split())
    return _CASES.get((name, sha256(text.encode()).hexdigest()[:16]))
