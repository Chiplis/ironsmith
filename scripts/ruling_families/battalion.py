"""Attacking with others, damage choices, party counts and damage as life loss."""
import re


def select(row, card):
    f = (card.get("card_faces") or [card])[0]
    name = f["name"]
    t = f.get("oracle_text", "").lower()
    r = row["comment"].lower().replace("’", "'")
    if "battalion —" in t:
        if r.startswith(("the effects of battalion abilities vary", "once a battalion ability has triggered")):
            return "battalion"
        if name == "Firemane Avenger" and r.startswith("if the target permanent or player is an illegal target"):
            return "illegal"
    if "can't attack alone" in t or "can't attack or block alone" in t:
        if name != "Toby, Beastie Befriender":
            for phrase, mode in (
                ("must attack if able", "must"), ("attacks or blocks", "both"),
                ("don't have to attack the same", "split"),
                ("if you control more than one", "pair"),
                ("can be declared as an attacker only", "stay"),
                ("has attacked or blocked", "stay"), ("has been declared as an attacker or blocker", "stay"),
                ("can't attack or block unless", "pair"), ("other creatures assigned to attack alongside", "split"),
            ):
                if phrase in r:
                    return "group:" + mode
    if "party" in t:
        if r.startswith("if a spell has a cost reduction based on the number of creatures in your party"):
            p = f["mana_cost"].lower()
            n = int(re.search(r"\{(\d+)\}", p)[1])
            return "party_price:" + str(n-2) + "".join(re.findall(r"\{([wubrg])\}",p))
        if r.startswith("if an ability of a creature counts the number of creatures in your party") and name not in {"Acquisitions Expert","Cascade Seer"}:
            return "party_count"
        if r.startswith("some cards refer to you having a") and name != "Coveted Prize":
            return "full:" + next(k.lower() for k in ("Cleric","Warrior","Rogue","Wizard") if k in f["type_line"])
    if r.startswith("damage dealt to a player causes that player to lose"):
        m = re.search(r"^spectacle ((?:\{[wubrg0-9]\})+)",t,re.M)
        if m:
            return "spectacle:" + m[1][1::3]
        if name in {"Cryptborn Horror","Gutterbones","Neheb, the Eternal","Rakdos, Lord of Riots"}:
            return "damage"
    if name in {"Gutterbones","Neheb, the Eternal"} and "if an opponent loses life" in r and ("leaves the game" in r or "loses the game" in r):
        return "gone"
    if name == "Neheb, the Eternal":
        if r.startswith("if an opponent loses life but neheb leaves"):
            return "removed"
        if r.startswith("neheb's ability checks only how much life"):
            return "recover"
        if r.startswith(("because it triggers at the beginning of a phase","you get a postcombat main phase")):
            return "phase"
    if name in {"Swiftblade Vindicator","Zetalpa, Primal Dawn"} and r.startswith("if an attacking creature with double strike and trample"):
        return "trample"
    if "assign its combat damage as though it weren't blocked" in t:
        if r.startswith("when assigning combat damage, you choose whether"):
            return "assign"
        if r.startswith("if blocked by a creature with banding"):
            return "band"
    if name == "Ninja Teen" and row["id"] in {45463,45465,45470,45471}:
        return "sneak"
    if name == "The Last Ronin's Technique" and row["id"] == 67061:
        return "sneak_tokens"
    if name in {"Chandra's Pyreling", "Chandra's Spitfire", "Wildfire Elemental","Chandra's Incinerator"} and r.startswith("combat damage is the damage"):
        return "noncombat"
