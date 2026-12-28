"""Off-turn casts, linked permissions, aftermath and rebound."""
CASES = {
    "Cast Through Time": {
        "finish": [10118], "restricted": [10120], "self": [10121],
        "buyback": [10123], "gone": [10130], "twice": [10131], "mandatory": [10134],
        "flashback": [10135],
    },
    "Ojer Pakpatiq, Deepest Epoch // Temple of Cyclical Time": {"optional": [46482], "fail": [46484]},
    "Taigam, Ojutai Master": {
        "died": [65052], "left": [65053], "self": [65055], "fail": [65056],
    },
    "Teferi, Mage of Zhalfir": {"teferi": [65659]},
    "Knowledge Pool": {
        "another": [37257], "multiple": [37258], "required": [37259],
        "countered": [37261], "land": [37262], "uncounterable": [37263],
        "timing": [37264], "theirs": [37265], "kicker": [37266],
    },
    "Spellweaver Helix": {
        "lost": [61443], "removed": [61444], "same": [61445], "one": [61446],
        "copy": [61448], "prohibit": [61449], "targets": [61450], "price": [61452],
        "choice": [61453], "split": [61454],
    },
    "Isochron Scepter": {"scepter": [34529]},
    "Panoptic Mirror": {"mirror": [47887], "empty": [47889], "price": [47890]},
    "Mizzix's Mastery": {"x": [43007], "decline": [43009], "remain": [43011], "timing": [43012]},
    "Mnemonic Deluge": {"timing": [43030], "x": [43031], "decline": [43033]},
    "Hive Mind": {"mandatory": [31182, 31183, 31184, 31185, 31188]},
    "Curse of Echoes": {"optional": [14704, 14706, 14708]},
    "Eye of the Storm": {"distinct": [22262], "restricted": [22265]},
    "Arcane Bombardment": {"reset": [2933], "prior": [2935], "original": [2936]},
    "Dovescape": {"uncounterable": [18010], "split": [18009]},
}


def select(row, card):
    name = row["card"]
    for key, ids in CASES.get(name, {}).items():
        if int(row["id"]) in ids:
            return key
    if name in {"Failure // Comply", "Farm // Market", "Reduce // Rubble", "Refuse // Cooperate",
                "Cut // Ribbons", "Heaven // Earth", "Start // Finish"}:
        t = row["comment"].lower().replace("’", "'")
        for prefix, key in [
            ("a spell with aftermath cast from a graveyard will always", "leave"),
            ("once you've started to cast a spell with aftermath", "moved"),
            ("if another effect allows you to cast a split card with aftermath from a graveyard", "grave"),
            ("if you cast the first half of a split card with aftermath during your turn", "priority"),
            ("split cards with aftermath have a new frame treatment", "frame"),
            ("if another effect allows you to cast a split card with aftermath from any zone other", "other"),
        ]:
            if t.startswith(prefix) and (key in {"leave", "moved"} or name.split(" // ")[0] in {"Farm", "Failure", "Reduce", "Refuse"}):
                return "after:" + key
