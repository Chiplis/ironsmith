"""Named damage effects and exact ruling clauses."""
from hashlib import sha256

CASES = {
    ('Archfiend of Spite', "13bb5923d0053c63"): "spite",  # 3151
    ('Archfiend of Spite', "193d02dc1f8d0ae0"): "spite",  # 3152
    ('Archfiend of Spite', "a1a4305f5b60e0e0"): "spite",  # 3153
    ('Archfiend of Spite', "f5d0c1c7d81f364e"): "spite",  # 3154
    ('Archfiend of Spite', "7f433365cb18a11d"): "spite",  # 3155
    ('Vengeful Pharaoh', "6d8de35e2a06b429"): "pharaoh",  # 72563
    ('Vengeful Pharaoh', "5d9745f0ed5e0175"): "pharaoh",  # 72564
    ('Vengeful Pharaoh', "518c0f255fe894d3"): "pharaoh",  # 72565
    ('Vengeful Pharaoh', "2d81c4e618007680"): "pharaoh",  # 72566
    ('Vengeful Pharaoh', "9e954de6f39f0c0e"): "pharaoh",  # 72568
    ('Burning-Eye Zubera', "7d0dc7f1aa71755d"): "zubera",  # 9103
    ('Rushing-Tide Zubera', "7e0a625bd02c82dd"): "zubera",  # 55307
    ('Fatal Blow', "68cee902e6f08151"): "history",  # 22875
    ('Final-Sting Faerie', "cb0df7dd98546184"): "history",  # 23713
    ('Furious Spinesplitter', "bf683046bf9ce700"): "history",  # 25456
    ('Gray Merchant of Asphodel', "661243e601ab8cee"): "history",  # 28507
    ('Indoraptor, the Perfect Hybrid', "506e358ff53ee8d3"): "history",  # 32862
    ('Neurok Commando', "2addf32eec8fa8d2"): "history",  # 45017
    ('Peer into the Abyss', "8feab45d0a6b3b2d"): "history",  # 48341
    ('Phial of Galadriel', "fd817dfb5ef7747a"): "history",  # 48801
    ('Knollspine Dragon', "73730beaa35fff73"): "dragon",  # 37248
    ('Knollspine Dragon', "40ed3e8893dab7db"): "dragon",  # 37249
    ('Knollspine Dragon', "e394c3431eb3ae22"): "dragon",  # 37250
    ('Thirsting Axe', "55f3d1ec682b1e8a"): "axe",  # 67836
    ('Thirsting Axe', "9f1f93c799d52437"): "axe",  # 67837
    ('Trophy Hunter', "4c59a9f3f21eff7c"): "death",  # 69892
    ('Unscythe, Killer of Kings', "0a9e5ec1666862e4"): "death",  # 71547
    ('Unscythe, Killer of Kings', "aa2398e218ee4f4e"): "death",  # 71548
    ('Unscythe, Killer of Kings', "a01ee88f6ed5236c"): "death",  # 71549
    ('Tivash, Gloom Summoner', "19e74590d7e75806"): "demon",  # 68828
    ('Tivash, Gloom Summoner', "b8b7f2253eddca0a"): "demon",  # 68829
    ('Hired Claw', "5cc5b235e49e028c"): "legal",  # 31138
    ('Oathsworn Vampire', "f978848cb8698044"): "legal",  # 46149
    ('Oathsworn Vampire', "70a0d6cf866d0250"): "legal",  # 46150
    ('Sanguine Indulgence', "b55fd13335b68af7"): "legal",  # 56023
    ('Sproutback Trudge', "66cd3a94271de0fd"): "legal",  # 62090
    ('Treacherous Greed', "c19ecdeba8199536"): "legal",  # 69608
    ('Fireglass Mentor', "c69c1be926bf29ba"): "mentor",  # 23949
    ('Thought-Stalker Warlock', "898898326216644b"): "mentor",  # 67973
}


def select(row, card):
    digest = sha256(row["comment"].encode()).hexdigest()[:16]
    return CASES.get((row["card"], digest))
