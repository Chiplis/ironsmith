"""Combat windows, declarations, blocker triggers and assigning damage."""
import re


def select(row, card):
    r = row["comment"].lower().replace("’", "'")
    f = (card.get("card_faces") or [card])[0]
    name = f["name"]
    text = f.get("oracle_text", "").lower()
    typ = f.get("type_line", "")
    if r.startswith("if a turn has multiple combat phases"):
        if "ability" in r:
            if "before attackers are declared" in text:
                return "window:ability"
            if name == "Acidic Dagger":
                return "window:dagger"
            if name == "Trap Runner":
                return "window:trap"
        if "Instant" in typ:
            cost = "".join(re.findall(r"\{([0-9wubrg])(?:/[wubrg])?\}", f["mana_cost"].lower()))
            if name == "Rapid Fire":
                return "window:rapid:" + cost
            if "before attackers are declared" in text:
                return "window:first:" + cost
            if "before blockers are declared" in text:
                return "window:before:" + cost
            if "after blockers are declared" in text:
                return "window:after:" + cost
    if "you may exert" in text and "as it attacks" in text:
        if r.startswith(("all cards in the amonkhet set that let you exert", "you can exert ")):
            return "exert"
        if r.startswith("if a creature has a targeted triggered ability that triggers when you exert"):
            return "exert_missing"
    if r.startswith("untapping an attacking creature") and name in {
        "Ahn-Crop Champion", "Combat Celebrant", "Copperhorn Scout", "Militia Rallier",
        "Dauntless Aven", "Tenth District Veteran", "Taranika, Akroan Veteran", "Bazaar Krovod",
        "Act of Heroism", "Aim High", "Djeru's Resolve", "Village Bell-Ringer",
    }:
        return "untap"
    if r.startswith("although a creature put onto the battlefield this way is attacking") and "Creature" in typ:
        cost = re.search(r"^sneak ((?:\{[wubrg0-9](?:/[wubrg])?\})+)", text, re.M)
        if cost:
            return "sneak:" + re.sub(r"/[wubrg]", "", cost.group(1))[1::3]
    if "banding" in text:
        for start, mode in (
            ("a maximum of one nonbanding creature", "limit"),
            ("creatures in the same band must", "split"),
            ("if a creature with banding attacks, it can team", "group"),
            ("if a creature in combat has banding, its controller assigns", "damage"),
        ):
            if r.startswith(start):
                return "band:" + mode
    if "dethrone" in text and name != "Dack's Duplicate":
        if r.startswith("once dethrone triggers"):
            return "dethrone:life"
        if r.startswith("dethrone doesn't trigger if"):
            return "dethrone:walker"
        if r.startswith("the +1/+1 counter is put on the creature before blockers"):
            return "dethrone:timing"
    n = re.search(r"afflict (\d+)", text)
    if n:
        for prefix, key in (
            ("afflict causes the defending player", "life"),
            ("afflict resolves before combat damage", "lethal"),
            ("if multiple creatures block a creature with afflict", "once"),
            ("if a creature is attacking a planeswalker, that planeswalker's controller", "walker"),
            ("if a creature has multiple instances of afflict", "twice"),
        ):
            if r.startswith(prefix):
                return "afflict:" + key + ":" + n.group(1)
    if "battlefront" in text and name in {"Worf, Defiant Commander","Korok, Liberated Rage","Kurn, Son of Mogh","Rite of Ascension"}:
        if r.startswith("battlefront abilities won't count"):
            return "front:walker"
        if r.startswith("opponents you attacked this turn that left the game"):
            return "front:gone"
        if r.startswith("it doesn't matter how many creatures you attacked a player with"):
            return "front:duplicates"
    if r.startswith("unless some effect explicitly says otherwise, a creature that can't attack you") and name in {
        "Ghostly Prison", "Propaganda", "Elephant Grass", "Blazing Archon", "Collective Restraint",
        "Koskun Falls", "Reverence", "Form of the Dragon", "Web of Inertia",
    }:
        return "defense"
    if r.startswith("a creature attacks alone if") and not card.get("card_faces") and name not in {"Emissary of Soulfire", "Rammas Echor, Ancient Shield", "Merchant of Truth"} and ("attacks alone" in text or re.search(r"^exalted\b",text,re.M)):
        return "alone"
    if r.startswith("it doesn't matter how many creatures you attacked a player with") and re.search(r"^melee\b",text,re.M):
        return "melee"
