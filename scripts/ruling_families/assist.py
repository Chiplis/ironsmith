"""Multiplayer payments, offers, attack constraints and combat destinations."""
import re


def select(row,card):
    text=row["comment"].lower().replace("’","'")
    name=row["card"]
    front=(card.get("card_faces") or [card])[0]
    oracle=front.get("oracle_text","").lower()
    if text.startswith(("assist allows another player to pay","only the generic mana portion of a spell's cost can be paid with assist",
                        "you may reveal a card with assist and discuss")) and "assist" in oracle:
        cost="".join(re.findall(r"\{([0-9WUBRGX])\}", front.get("mana_cost",""))).lower()
        if cost and cost[0] in '0123456789x':
            key = "tax" if text.startswith("assist") else "colors" if text.startswith("only") else "targets"
            return f"assist:{key}:{cost}"
    if text.startswith("if an effect stops a token from attacking a specific player"):
        m=re.search(r"^encore ((?:\{[0-9wubrg]\})+)", oracle, re.M)
        if m and "Creature" in front.get("type_line",""):
            return "encore:"+"".join(re.findall(r"\{([0-9wubrg])\}",m[1]))
        return "shared:encore:3b"
    if text.startswith("if a creature is attacking a planeswalker, that planeswalker's controller is the defending player."):
        return "shared:defender"
    if text.startswith("you choose the player, planeswalker, or battle each warrior token is attacking") and (m:=re.search(r"^mobilize ([1-9])\b",oracle,re.M)):
        return "mobilize:"+m[1]
    if name.startswith("Tempt with ") and text.startswith(("after each opponent has decided", "your opponents decide in turn order",
                  "none of the creature cards in graveyards are targeted", "if the creature you control is an illegal target")):
        return "illegal" if text.startswith("if the creature") else "offer"
    if text.startswith("if something is goaded but the player who goaded it has left"):
        return "shared:departed"
    if text.startswith("if you leave the game, any creatures you've goaded remain"):
        return "shared:expires"
    if text.startswith("being goaded more than once by the same player"):
        return "shared:repeat"
    if text.startswith("when you goad a creature, that creature must attack"):
        return "shared:goad"
    if name=="Baeloth Barrityl, Entertainer" and text.startswith("unlike most similar effects, baeloth"):
        return "baeloth"
    if name=="Disrupt Decorum" and text.startswith("creatures that enter the battlefield after"):
        return "decorum"
    if name=="Geode Rager" and text.startswith("creatures that enter the battlefield or come under"):
        return "rager"
