"""Gift announcements, casualty payments and mandatory sacrifices."""
import re


def select(row, card):
    t = row["comment"].lower().replace("’", "'")
    if not any(k in t for k in ("gift", "casualty", "players can only respond once")):
        return
    f = (card.get("card_faces") or [card])[0]
    text = f.get("oracle_text", "")
    cost = f.get("mana_cost", "")
    if not cost or not re.fullmatch(r"(?:\{(?:[WUBRG]|\d+)\})+", cost):
        return
    mana = "".join("C" * int(p) if p.isdigit() else p for p in re.findall(r"\{(.*?)\}", cost))
    if t.startswith("players can only respond once") and "the creature you sacrificed" in t:
        if re.search(r"as an additional cost to cast this spell, sacrifice (?:a creature|an artifact|an artifact or (?:a )?creature)\.", text, re.I):
            return f"sac:{mana}"
    n = re.search(r"^Casualty (\d+)", text, re.M)
    if n and t.startswith(("if you pay the casualty cost of a spell,", "casualty n means", "you may sacrifice only one creature to pay a spell's casualty cost")):
        rule = "order" if t.startswith("if") else "payment"
        return f"{rule}:{mana}:{n[1]}"
    gift = re.search(r"^Gift (?:an? )(tapped Fish|card|Food|Treasure|Octopus|extra turn)", text, re.M)
    if not gift:
        return
    perm = not re.search(r"Instant|Sorcery", f["type_line"])
    if t.startswith("you can't pay a gift cost more than once"):
        return "once"
    if t.startswith("if you copy a spell for which the gift was promised"):
        rule = "copyperm" if perm else "copy"
    elif t.startswith("some instant or sorcery spells require alternative or additional targets"):
        return "shared:targets"
    elif t.startswith("for permanent spells with gift"):
        if not perm:
            return "shared:permanent"
        rule = "permanent"
    elif t.startswith("for instants and sorceries with gift"):
        if row["card"] != "Cruelclaw's Heist":
            return "shared:order"
        rule = "resolve"
    elif t.startswith("as an additional cost to cast a spell with gift"):
        rule = "announce"
    elif t.startswith("if a spell for which the gift was promised is countered"):
        rule = "counter"
    elif t.startswith("in the main set, there are four different kinds of gifts"):
        rule = "permanent" if perm else "resolve"
    else:
        return
    return f"{rule}:{mana}:{gift[1]}"
