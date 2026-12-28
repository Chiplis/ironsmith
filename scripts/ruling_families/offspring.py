"""Paid entry triggers, fabricate modes and graveyard copy activation costs."""
import re


def select(row, card):
    t = row["comment"].lower().replace("’", "'")
    oracle = card.get("oracle_text", "")
    if row["card"] == "Securitron Squadron" and t.startswith((
            "for example, if you pay securitron squadron's squad cost three times",
            "if securitron squadron enters the battlefield at the same time as one or more creature tokens")):
        return "squad:securitron"
    for kind in ("offspring", "squad"):
        if not any(line.startswith((kind + " ", kind + "—")) for line in oracle.lower().splitlines()):
            continue
        if t.startswith(f"if the spell is countered, the {kind} ability will not trigger"):
            return f"{kind}:counter"
        if t.startswith((f"if the spell resolves but the creature with {kind} leaves",
                         f"if the spell resolves but the permanent with {kind} leaves")):
            return f"{kind}:gone"
        if t.startswith(("the token created by the offspring ability isn't",
                         "the tokens created by the squad ability aren't")):
            return f"{kind}:uncast"
        if ("Creature" in card["type_line"] and
                t.startswith(("in the rare case where the creature doesn't have the offspring ability",
                              "if, for some reason, the creature doesn't have the squad ability",
                              "if, for some reason, the permanent doesn't have the squad ability"))):
            return f"{kind}:removed"
        if t.startswith("you may pay the squad cost any number of times."):
            return "squad:multiple"
        if t.startswith("you can pay an offspring cost only once"):
            return "offspring:once"
    if m := re.search(r"^Fabricate (\d+)", oracle, re.M):
        if "as fabricate resolves" in t and t.startswith("if you can't put"):
            return "gone:" + m[1]
        if t.startswith(("you choose whether to put +1/+1 counters on the creature or create servo tokens",
                         "fabricate doesn't cause the creature with the ability to enter")):
            return "fabricate:" + m[1]
    m = re.search(r"^(Embalm|Eternalize)[ —]((?:\{[0-9WUBRG]\})+)(, Discard a card\.)?", oracle, re.M)
    if not m:
        return None
    if t.startswith(("once you've activated an embalm ability", "once you've activated an eternalize ability")):
        key = "exile"
    elif t.startswith(("if a spell or ability puts a creature card with embalm into your graveyard during your main phase",
                       "if a creature card with eternalize is put into your graveyard during your main phase")):
        key = "priority"
    elif t.startswith("several cards have an eternalize cost that includes") and m[3]:
        key = "discard"
    else:
        return None
    return key + ":" + m[2].replace("{", "").replace("}", "") + ("d" if m[3] else "")
