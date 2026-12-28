"""Glimpse through God-Eternal Bontu and Ghostly Flame, guarded by card and ruling text."""
from hashlib import sha256

CASES = {
    ('Ghostly Flame', "85da0c36d3fa3f4f"): "ghostly_flame",  # 26530
    ('Glimpse of Tomorrow', "0498008078cc888e"): "glimpse_of_tomorrow",  # 27237
    ('Glimpse of Tomorrow', "ef96e76a858f818b"): "glimpse_of_tomorrow",  # 27239
    ('Glimpse the Impossible', "e90f0a542ed731bc"): "glimpse_the_impossible",  # 27259
    ('Glint-Sleeve Siphoner', "d939782cef1e13e2"): "glintsleeve_siphoner",  # 27281
    ("Glissa's Retriever", "f9b0bcf607727d16"): "glissas_retriever",  # 27307
    ('Glistening Oil', "6def14ebca21b011"): "glistening_oil",  # 27311
    ('Gloom', "f9fb6aff465056e0"): "gloom",  # 27356
    ('Gloom', "d6517b0f8e728ee3"): "gloom",  # 27357
    ('Gloom', "09b92d128d021f3e"): "gloom",  # 27358
    ('Gloom Sower', "345ae9c4b194a8eb"): "gloom_sower",  # 27361
    ('Glorfindel, Dauntless Rescuer', "66e6d0fe7e760710"): "glorfindel",  # 27371
    ('Glorious End', "29681a326b31e158"): "glorious_end",  # 27377
    ('Glorious End', "801715fd738eadf4"): "glorious_end",  # 27379
    ('Glorious Sunrise', "41152c52af933855"): "glorious_sunrise",  # 27396
    ('Glory to the Empire!', "3d0d4d981adf8761"): "glory_to_the_empire",  # 27398
    ('Glory to the Empire!', "92e8e67327b74c29"): "glory_to_the_empire",  # 27399
    ('Glory to the Empire!', "b0ac06ecdb4e6281"): "glory_to_the_empire",  # 27400
    ('Glory to the Empire!', "d9984238e4b4d9d1"): "glory_to_the_empire",  # 27401
    ('Glowcap Lantern', "5b5a92dd17fff176"): "glowcap_lantern",  # 27421
    ('Gluntch, the Bestower', "33fdf756230d5603"): "gluntch",  # 27436
    ('Gluttonous Hellkite', "a24ebe207488219a"): "gluttonous_hellkite",  # 27446
    ('Glyph of Delusion', "dd2bd1963a64daba"): "glyph_of_delusion",  # 27469
    ('Glyph of Life', "e3b665fd70e7b240"): "glyph_of_life",  # 27470
    ('Glyph of Life', "901b6d1d32ced1b0"): "glyph_of_life",  # 27471
    ('Glyph of Reincarnation', "37e9712c7c13b409"): "glyph_of_reincarnation",  # 27472
    ('Glyph of Reincarnation', "2f99877445becf23"): "glyph_of_reincarnation",  # 27473
    ('Gnarled Sage', "a5c206cb5f875fd1"): "gnarled_sage",  # 27502
    ('Gnoll War Band', "21b29055611f529c"): "gnoll_war_band",  # 27538
    ('Gnostro, Voice of the Crags', "1428ff9db82f6e7c"): "gnostro",  # 27542
    ("Go-Shintai of Life's Origin", "e1315ebbf6ee7db1"): "goshintai_of_lifes_origin",  # 27554
    ('Goblin Assault', "eb81f7201f7ca17b"): "goblin_assault",  # 27565
    ('Goblin Balloon Brigade', "1199df65f15917d3"): "goblin_balloon_brigade",  # 27567
    ('Goblin Blast-Runner', "f12a42276ccd7c90"): "goblin_blastrunner",  # 27582
    ('Goblin Bomb', "00a45e5b2a262fc7"): "goblin_bomb",  # 27585
    ('Goblin Bushwhacker', "14c735c6e8d6980c"): "goblin_bushwhacker",  # 27587
    ('Goblin Clearcutter', "108e75388dc8fbb9"): "goblin_clearcutter",  # 27604
    ('Goblin Festival', "98f9505435f4be78"): "goblin_festival",  # 27619
    ('Goblin Festival', "743dc30fe3e0b638"): "goblin_festival",  # 27620
    ('Goblin Flectomancer', "ecc085a90f5e7258"): "goblin_flectomancer",  # 27624
    ('Goblin Flectomancer', "d5672954d38bd848"): "goblin_flectomancer",  # 27625
    ('Goblin Furrier', "712b50510e6c9667"): "goblin_furrier",  # 27631
    ('Goblin Game', "463dd01b17c469d7"): "goblin_game",  # 27633
    ('Goblin Gathering', "4bd12575d8cd2c17"): "goblin_gathering",  # 27635
    ('Goblin Grenadiers', "58165f1c46e672dc"): "goblin_grenadiers",  # 27659
    ('Goblin Grenadiers', "1097a3fb8642137f"): "goblin_grenadiers",  # 27660
    ('Goblin Kaboomist', "637e43d90b725d8f"): "goblin_kaboomist",  # 27668
    ('Goblin Masons', "4a104886274bdd63"): "goblin_masons",  # 27673
    ('Goblin Medics', "663ecc24b871c418"): "goblin_medics",  # 27676
    ('Goblin Psychopath', "c847fa0a325005fc"): "goblin_psychopath",  # 27697
    ('Goblin Pyromancer', "4c414d5bb8f7f078"): "goblin_pyromancer",  # 27698
    ('Goblin Razerunners', "bdef50ae29945758"): "goblin_razerunners",  # 27708
    ('Goblin Scouts', "56423b3dd4e5ac31"): "goblin_scouts",  # 27725
    ('Goblin Spymaster', "3d072c19555e6469"): "goblin_spymaster",  # 27732
    ('Goblin Test Pilot', "0dcccca560e90737"): "goblin_test_pilot",  # 27739
    ('Goblin Test Pilot', "00967f9fc939122c"): "goblin_test_pilot",  # 27740
    ('Goblin Test Pilot', "721d61661c1c3f23"): "goblin_test_pilot",  # 27741
    ('Goblin Vandal', "fa726b96ac235ea8"): "goblin_vandal",  # 27751
    ('Goblin War Drums', "e413c2e661c856cd"): "goblin_war_drums",  # 27753
    ('Goblinslide', "bbe87dcfc8786314"): "goblinslide",  # 27768
    ('God-Eternal Bontu', "44af7b4a786479a2"): "godeternal_bontu",  # 27769
    ('God-Eternal Bontu', "67a5cae49ac058b6"): "godeternal_bontu",  # 27771
}


def select(row, card):
    digest = sha256(row["comment"].encode()).hexdigest()[:16]
    return CASES.get((row["card"], digest))
