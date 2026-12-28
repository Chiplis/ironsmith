"""Tap costs, triggers, state and already-tapped targets."""
from hashlib import sha256


_CASES = {
    ('Abyssal Hunter', "052843cce07ca9a4"): "tap",  # 278
    ('Agitator Ant', "e5bc50158297e908"): "other",  # 1180
    ('Akiri, Fearless Voyager', "65d7a3d73944bb01"): "activate",  # 1373
    ('Amulet of Vigor', "ade0ed6b2de43b6d"): "entry",  # 2050
    ("Angel's Trumpet", "d7cf10391b0171ca"): "other",  # 2355
    ('Armored Scrapgorger', "5e6311de7a2c1b8e"): "trigger",  # 3533
    ('Berg Strider', "b68d40092c3529e5"): "tap",  # 6124
    ('Boiling Rock Rioter', "465528afad99240d"): "cost",  # 7599
    ('Braided Net // Braided Quipu', "1cbb53ef559c7636"): "tap",  # 8157
    ('Brightmare', "aafed166bad78a09"): "tap",  # 8581
    ('Burn at the Stake', "6df6a949fadf38bb"): "stack",  # 9053
    ('Burn at the Stake', "1b80794b08ed1f8a"): "stack",  # 9055
    ("Castaway's Despair", "6da5697885702c8d"): "aura",  # 10136
    ("Chosen of Markov // Markov's Servant", "97f71b83e6eb7b54"): "cost",  # 11347
    ('Code of Constraint', "08317351c49e05ba"): "spell",  # 12124
    ('Colossification', "0a98f1005f2f91b5"): "aura",  # 12395
    ('Containment Membrane', "b6c9057e39919144"): "aura",  # 13112
    ('Crackleburr', "ea8f7fabbffedd0e"): "cost",  # 13801
    ('Crackleburr', "93404410089ec012"): "cost",  # 13802
    ('Crackleburr', "81671d2712e181b1"): "cost",  # 13803
    ('Crimestopper Sprite', "79c2efc1a0cf2eb5"): "tap",  # 14045
    ('Deadshot', "ddcb3c998c92c71d"): "spell",  # 15826
    ('Deathless Ancient', "37bf9d65fd541024"): "cost",  # 15937
    ('Deeproot Pilgrimage', "8e7af904dc7ebe07"): "stack",  # 16168
    ('Depala, Pilot Exemplar', "768d0941cce3162b"): "trigger",  # 16564
    ('Depose // Deploy', "fa6367b3af5ead88"): "spell",  # 16571
    ('Dionus, Elvish Archdruid', "9ce0743ba3ba7191"): "entry",  # 17152
    ('Dionus, Elvish Archdruid', "5ef07491f21a2efd"): "entry",  # 17154
    ('Dionus, Elvish Archdruid', "1ecc39b9862df0aa"): "entry",  # 17156
    ("Embalmer's Tools", "f1e6286d0e2b4381"): "cost",  # 20218
    ('Emmara, Soul of the Accord', "dc38732e3a8380ee"): "trigger",  # 20540
    ('Entrancing Lyre', "59e3676afb87aa3d"): "tap",  # 20980
    ('Fallowsage', "f561c7fd7ccc4322"): "trigger",  # 22656
    ('Fifty Feet of Rope', "438a5fd095bb4283"): "tap",  # 23618
    ('Frost Titan', "dd4f03a2ebeaf957"): "tap",  # 25297
    ('Grand Architect', "3f7d850dbc35dc2a"): "cost",  # 28268
    ('Guardian of New Benalia', "9762a64bf3f0b9f6"): "activate",  # 29224
    ('Guardian of Tazeem', "f2e57274b676c7cc"): "tap",  # 29226
    ('Gyome, Master Chef', "ef727c056297c9e9"): "activate",  # 29466
    ('Harrier Strix', "58d07644951649f2"): "tap",  # 29974
    ('Hold for Questioning', "da38e89ac1f2085f"): "aura",  # 31267
    ('Holy Justiciar', "94195602b69668e2"): "tap",  # 31314
    ('Homarid Warrior', "6ce447cabcc95d15"): "activate",  # 31316
    ('Icehide Troll', "565159204f5de9f3"): "activate",  # 32136
    ('Immersturm Predator', "cee93db79fa57592"): "trigger",  # 32437
    ('Impelled Giant', "e163ba374ef332df"): "cost",  # 32535
    ('Insolence', "2bd05c5eb3da2988"): "trigger",  # 33285
    ('Insolence', "0077c305fa4cb4c7"): "trigger",  # 33286
    ('Invasion of Kamigawa // Rooftop Saboteurs', "5962221b926ff192"): "tap",  # 33856
    ('Isshin, Two Heavens as One', "c370ca69d87ba974"): "trigger",  # 34551
    ('Judge of Currents', "f5783e2b2a3ca6a5"): "trigger",  # 35535
    ('Koma, Cosmos Serpent', "cc6dd8ff4eabae1f"): "tap",  # 37357
    ('Lorthos, the Tidemaker', "3ab9d772f60eec7e"): "tap",  # 39653
    ('Lullmage Mentor', "acbe657ad6c753bc"): "cost",  # 39870
    ('Lust for War', "8b6331a9e2d222bc"): "trigger",  # 40023
    ('Magda, Brazen Outlaw', "337100909767b20e"): "trigger",  # 40224
    ('Master of Diversion', "665de4b6ab210b66"): "tap",  # 41222
    ('Merfolk Trickster', "f5df49af52cddaa3"): "tap",  # 41796
    ('Mind Spiral', "bfba78aaa1ecbe0e"): "spell",  # 42255
    ("Mishra's Helix", "f04ecd0e26c8a472"): "tap",  # 42754
    ("Necromancer's Familiar", "59c803836a328a2a"): "activate",  # 44729
    ('Night Market Lookout', "73a7d9fdf743a44a"): "trigger",  # 45207
    ('Onslaught', "9efe3b65f0e545e6"): "tap",  # 46871
    ('Paralyze', "c7654900f1696bc2"): "aura",  # 47954
    ('Paralyzing Grasp', "a9ee8b4fb675dabf"): "aura",  # 47959
    ('Patron Wizard', "98c506307d755337"): "cost",  # 48223
    ('Permafrost Trap', "a64579931240d2f0"): "spell",  # 48497
    ('Persistent Petitioners', "3c7c4e1c3651aea2"): "cost",  # 48534
    ('Protocol Knight', "57773e8265594a1f"): "tap",  # 50573
    ('Reckless Racer', "bed636d96e2e4ece"): "trigger",  # 52626
    ('Referee Squad', "268d98f1178cd604"): "tap",  # 52791
    ('Renegade Wheelsmith', "c8823dd0acbeed40"): "trigger",  # 53167
    ('Repel the Darkness', "48973d28a2d32718"): "spell",  # 53217
    ('Royal Decree', "3e8ad8b421667e9a"): "trigger",  # 55062
    ('Samite Herbalist', "c7852f30d308e770"): "stack",  # 55839
    ('Sangrophage', "87c930756a2aeadb"): "other",  # 56013
    ('Scaretiller', "a31355d4acf6409b"): "stack",  # 56501
    ('Seasoned Hallowblade', "279f078a57f268d8"): "activate",  # 57209
    ('Seasoned Marshal', "3fcf6b8a5d706461"): "tap",  # 57210
    ('Seeker of Slaanesh', "5756e1920da1133f"): "other",  # 57375
    ('Sigil Tracer', "bb3edb88304cb668"): "cost",  # 59065
    ('Singing Bell Strike', "46b03700fc9d7e5a"): "aura",  # 59371
    ('Sleep', "0c19647118086a39"): "spell",  # 59992
    ('Soul of Windgrace', "5a6aabe1c3b20503"): "activate",  # 60997
    ('Spireside Infiltrator', "8b74f1ab12b0d2e9"): "trigger",  # 61729
    ('Spirit Shackle', "4601a4bbcf6e5441"): "trigger",  # 61754
    ('Springleaf Drum', "5ef9558bc7cb6995"): "cost",  # 62070
    ('Stabbing Pain', "34806dee7c1147a1"): "spell",  # 62190
    ('Sulu, Space Swashbuckler', "a245328ad1ef65de"): "trigger",  # 63698
    ('Sunblast Angel', "8238619f4a475df8"): "other",  # 64037
    ('Suppression Ray // Orderly Plaza', "eb53c48cfdfa16a3"): "spell",  # 64232
    ('Surgespanner', "f561c7fd7ccc4322"): "trigger",  # 64285
    ("Survivors' Encampment", "f031872ef96d85c3"): "cost",  # 64396
    ('Thunder Lasso', "533eab6bbd519513"): "tap",  # 68344
    ('Topple the Statue', "559477d9dbdbc0b2"): "spell",  # 69124
    ('Towering Thunderfist', "1c6314c0f34366c0"): "other",  # 69312
    ('Tyvar, the Pummeler', "1f6990057123ba45"): "activate",  # 70583
    ('Underrealm Lich', "b8d1b88e22ebcbfb"): "activate",  # 71227
    ('Unrooted Ancestor', "233513054a15088c"): "activate",  # 71531
    ('Vampire Envoy', "f56a284504aa6a98"): "trigger",  # 72071
    ('Vantress Transmuter // Croaking Curse', "f2878de2fa53e2cb"): "spell",  # 72208
    ('Verity Circle', "776241a9ba5fa390"): "trigger",  # 72730
    ('Verity Circle', "2eb6282bdfab3a63"): "trigger",  # 72732
    ('Veteran of the Depths', "f5783e2b2a3ca6a5"): "trigger",  # 72830
    ('Warchanter Skald', "6d4ad61ebe88ada3"): "trigger",  # 74220
    ('Warchanter Skald', "0b992e80eb5ba0a5"): "trigger",  # 74221
    ('Weight of Conscience', "426866495fe4d9a0"): "cost",  # 74771
    ('Wicked Wolf', "bdd3ca8c9468ebdf"): "activate",  # 75086
    ('Wulfgar of Icewind Dale', "43acb1dbe26161d5"): "trigger",  # 76152
    ('Yosei, the Morning Star', "8769811a5f2b5b60"): "other",  # 76474
    ('Zar Ojanen, Scion of Efrava', "db304541cfadf5ea"): "stack",  # 76646
}


def select(row, card):
    text = " ".join(row["comment"].split())
    return _CASES.get((row["card"], sha256(text.encode()).hexdigest()[:16]))
