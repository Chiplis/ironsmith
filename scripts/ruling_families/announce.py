"""Costs paid before priority returns, including tap groups and hand reveals."""
import re


def mana(price):
    return "".join("C" * int(pip) if pip.isdigit() else "C" if pip == "X" else pip
                   for pip in re.findall(r"\{([0-9WUBRGCX]+)\}", price))


def select(row, card):
    text = row["comment"].replace("’", "'").lower()
    name = row["card"]
    front = (card.get("card_faces") or [card])[0]
    oracle = front.get("oracle_text", "")
    price = mana(front.get("mana_cost", ""))
    if text.startswith("you must sacrifice exactly one ") and "sacrifice" in oracle:
        other = {"Anchor to Reality":"artifact", "Shrapnel Blast":"artifact_only",
                 "Final Flare":"enchantment", "Heartfire":"planeswalker", "Merciless Resolve":"land",
                 "Bone Shards":"discard", "Spark Harvest":"CCCB", "Lash of the Balrog":"CCCC",
                 "Bayou Groff":"CCC"}.get(name, "creature")
        return f"sac:{price}:{other}"
    if text.startswith("if a spell has a cost reduction based on the number of creatures in your party, no player"):
        return f"party:{price}"
    if text.startswith(("if a card in your hand is already revealed (perhaps",
                        "if a cost to cast a spell includes revealing a card,")):
        showing = re.search(r"behold (?:a|an) (Dragon|Kithkin|Goblin|Merfolk|Elf|Elemental)", oracle)
        if showing and "additional cost to cast" in oracle and name != "Celestial Reunion":
            if "and exile it" in oracle:
                return None
            kind = "again" if "already revealed" in text else "duration"
            return f"{kind}:{price}:{showing[1]}"
    if text.startswith("if a card with a renew ability is put into your graveyard during your turn"):
        match = re.search(r"Renew — ([^,]+), Exile this card", oracle)
        if match:
            return "renew:" + mana(match[1])
    if text.startswith("you can activate the last ability only if") and "graveyard" in text:
        ability = oracle.splitlines()[-1]
        return "grave:" + mana(ability.split(":")[0])
    if text.startswith("if a desert has an ability with a cost of") and "Sacrifice a Desert:" in oracle:
        return "desert:" + mana(oracle.splitlines()[-1].split(":")[0])
    if text.startswith("you can activate the sacrifice ability while this card is tapped.") and name.endswith(" of Ramos"):
        return f"ramos:{mana(oracle.splitlines()[-1])}"
    if text.startswith(("you may sacrifice multicolored creatures as part of the cost of the search",
                        "to activate the ability, you must sacrifice three different creatures",
                        "you may sacrifice the herald itself")) and name.endswith("'s Herald"):
        colors = re.findall(r"(white|blue|black|red|green) creature",oracle.split(":")[0])
        symbols = "".join(dict(white="W",blue="U",black="B",red="R",green="G")[c] for c in colors)
        return f"herald:CC{price}:{symbols}"
    if text.startswith("you may tap any untapped permanents you control with the appropriate creature type"):
        m = re.search(r"Tap (two|five) untapped (\w+)s you control", oracle)
        if m:
            return f"tap:{m[2]}:{2 if m[1]=='two' else 5}"
    if text.startswith("if you cast this as normal during your main phase, it will enter the battlefield"):
        ability = next(line for line in oracle.splitlines() if "activate only as a sorcery" in line.lower())
        return f"first:{price}:{mana(ability.split(':')[0])}"
    if text.startswith("you can pay either of the two costs (but not both") and name.endswith(" Shard"):
        return f"shard:{mana(oracle.split(':')[0])[-1]}"
    if text.startswith("you can activate") and "already tapped" in text and name in {
        "Prognostic Sphinx", "Dream Trawler", "Drudge Sentinel", "Iron-Shield Elf", "Immersturm Predator"
    }:
        return "tapped"
    if name == "Chained Brute" and "already untapped" in text:
        return "tapped"
    if name == "Quirion Ranger" and text.startswith("returning the forest you control to its owner's hand is the cost"):
        return "forest"
    if text.startswith("you may tap any untapped") and name in {
        "Tangle Tumbler", "Baylen, the Haymaker", "Meria, Scholar of Antiquity"
    }:
        return "group"
