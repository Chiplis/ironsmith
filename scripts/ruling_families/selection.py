"""Target timing and face-down characteristics. Untargeted hosts get a
separate targeted comparison, explicitly labelled as shared coverage.
"""

import re


def select(row, card):
    n = row["card"]
    t = row["comment"].replace("’", "'").strip().lower()
    if t.startswith("the creature spell is a 2/2 creature spell with ward {2}"):
        return "disguise"
    if t.startswith("the trigger occurs when you use the morph ability"):
        cost = re.search(r"^Morph ((?:\{[WUBRG0-9X]\})+)", card.get("oracle_text", ""), re.M)
        if cost:
            return "morph:" + cost[1].replace("{", "").replace("}", "")
    if t == "triggers when any permanent is turned face up, not just a creature.":
        return "observer"
    if t.startswith(("each creature turned face down this way or put onto the battlefield this way is a 2/2 cyberman", "if the face-down card has a morph ability,", "if, for any reason, the face-down creature is turned face up, the effect making it a cyberman")):
        return "cyber" if n == "Cyber Conversion" else "shared:cyber"
    if t.startswith("if a prepare spell with one or more targets has no legal targets"):
        if card.get("layout") == "prepare" and len(card.get("card_faces", [])) == 2:
            if "target " not in card["card_faces"][1]["oracle_text"].lower():
                return "shared:prepare-control"
        elif n in {"Codie, Ravenous Codex", "Hexhaven Dueling Arena"}:
            return "shared:prepare"
    if n in {"Delay", "Suspend"}:
        for prefix, key in [
            ("if the first triggered ability of suspend", "counter-tick"),
            ("if the second triggered ability is countered", "counter-cast"),
            ("when the last time counter is removed, the second triggered", "grant"),
            ("cards exiled with suspend are exiled face up", "grant"),
            ("due to a recent rules change to suspend", "decline"),
            ('if an effect refers to a "suspended card,"', "status"),
            ("a creature cast using suspend will enter", "haste"),
        ]:
            if t.startswith(prefix):
                return key
        if n == "Delay" and t.startswith("if the spell requires any targets"):
            return "grant"
    if t.startswith("if the spell requires any targets, those targets are chosen when the spell is finally cast"):
        if n == "Petrified Plating":
            return "aura"
        if re.search(r"^Suspend (\d+|X)\b", card.get("oracle_text", ""), re.M):
            return "shared:suspend-control"
        return "shared:suspend"
