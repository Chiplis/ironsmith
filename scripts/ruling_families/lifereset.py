"""Independent clauses for loss prevention, win checks and life changes."""
from hashlib import sha256

CASES = {
    ("Lich's Mirror", "120c07b3d4961347"): "mirror",  # 38645
    ("Lich's Mirror", "738038bd90dc5872"): "mirror",  # 38646
    ("Lich's Mirror", "35e908f5b2a8b71b"): "mirror",  # 38652
    ("Lich's Mirror", "ff90ced70e3de282"): "mirror",  # 38660
    ("Lich's Mirror", "003a2591c5c42223"): "mirror",  # 38661
    ('Approach of the Second Sun', "5023103860cfb3bd"): "approach",  # 2725
    ('Approach of the Second Sun', "85d2a1aab383f07e"): "approach",  # 2726
    ('Approach of the Second Sun', "9abc22b7b592352c"): "approach",  # 2727
    ('Approach of the Second Sun', "fb8bd3b68bd652ff"): "approach",  # 2729
    ('Approach of the Second Sun', "dba7570e885f2641"): "approach",  # 2730
    ('Happily Ever After', "9625d1ea9b953b0e"): "happily",  # 29832
    ('Happily Ever After', "d80b2fce4e9fcdd9"): "happily",  # 29834
    ('Happily Ever After', "e45bea326e1f4443"): "happily",  # 29836
    ('Happily Ever After', "821f2738975d80ac"): "happily",  # 29837
    ('Happily Ever After', "88d6c64fdf289d46"): "happily",  # 29838
    ("Azor's Elocutors", "98b3248b87eeee99"): "check",  # 4709
    ("Liliana's Contract", "a77b5709964a3547"): "check",  # 38975
    ('Simic Ascendancy', "d1f6d5ffe26dccb9"): "check",  # 59319
    ('Simic Ascendancy', "0fda740d2da2f987"): "check",  # 59320
    ("Thassa's Oracle", "2e23ffa16400c7c0"): "check",  # 66425
    ("Maze's End", "efccf88e9e0aed05"): "check",  # 41385
    ("Maze's End", "6e1c4a622426e40c"): "check",  # 41388
    ('Cloudsteel Kirin', "c5969bbda4b7f34d"): "team",  # 12021
    ('Courageous Resolve', "056d498b15c4286c"): "team",  # 13582
    ('Exquisite Archangel', "c82dcbc116b9b093"): "team",  # 22162
    ('The Golden Throne', "182901cf3c1d8a24"): "team",  # 67001
    ('Arbiter of Knollridge', "b3564341a28de58a"): "team",  # 2863
    ('Axis of Mortality', "8b654446eea23cca"): "team",  # 4661
    ('Phial of Galadriel', "322ecaee7c473394"): "team",  # 48800
    ('Axis of Mortality', "0a2047489d8d2b9b"): "set",  # 4660
    ('Phial of Galadriel', "e663ea4a6893c05c"): "set",  # 48797
    ('Providence', "42e5ccd928742316"): "set",  # 50603
    ('Reverse the Sands', "a53d795864926388"): "set",  # 53721
    ('Reverse the Sands', "4f832b43f8e52d79"): "set",  # 53722
    ('Scourge of the Skyclaves', "076a55edfe07b07b"): "set",  # 56758
    ('Sway of the Stars', "de23db905f378569"): "set",  # 64561
    ('Tainted Remedy', "687b24b310ac679f"): "set",  # 65091
    ('Amass the Components', "9cb8eb0cf92b051c"): "deck",  # 1905
    ('Combustible Gearhulk', "c9dcd68ff81664e8"): "deck",  # 12443
    ('Cruel Ultimatum', "8ada792e19bcea1b"): "deck",  # 14219
    ("Sphinx's Revelation", "4ab94775912e2029"): "deck",  # 61531
    ('Jace, Wielder of Mysteries', "9aa707aa170b865c"): "deck",  # 34830
    ('Laboratory Maniac', "ea39f251ab4350c7"): "deck",  # 37815
    ('Herald of Eternal Dawn', "32c063f7c52423b0"): "prevent",  # 30608
    ('Herald of Eternal Dawn', "f3850cc37129d1d1"): "prevent",  # 30609
    ('Phage the Untouchable', "424a629cf6c54c19"): "prevent",  # 48650
    ('Tavern Swindler', "2807e81ef97448a4"): "prevent",  # 65490
    ('Angel of Destiny', "76c98db6257b355d"): "battle",  # 2263
    ('Angel of Destiny', "3c44a83027f6314c"): "battle",  # 2264
    ('Angel of Destiny', "33a97a531fe8979e"): "battle",  # 2266
    ('Kjeldoran Gargoyle', "a6026fb53d075c85"): "battle",  # 37087
    ('Spirit Link', "efb29d1d4467ff57"): "battle",  # 61751
    ('Strixhaven Stadium', "91290a44b0018bd4"): "battle",  # 63372
    ('Strixhaven Stadium', "a157a85eee43bc46"): "battle",  # 63373
    ('Exquisite Archangel', "6a1ed6e75c6896c5"): "battle",  # 22158
    ('Angelheart Vial', "5c99e9e16fc01c90"): "late",  # 2362
    ('Darien, King of Kjeldor', "2ca434b280ef7da2"): "late",  # 15281
    ('Tamanoa', "d17f385fa9a63304"): "late",  # 65242
    ('Blazing Sunsteel', "1305cba0ce0c0e57"): "battle",  # 6760
    ("Curse of Fool's Wisdom", "1bd9d7fd4772a0b9"): "late",  # 14711
    ('Armadillo Cloak', "7c5f0120699a4400"): "late",  # 3468
}


def select(row, card):
    digest = sha256(row["comment"].encode()).hexdigest()[:16]
    return CASES.get((row["card"], digest))
