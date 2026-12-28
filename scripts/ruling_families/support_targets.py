"""CR 601.2c–d, 608.2b, bolster, support and protection. Numeric IDs use the frozen snapshot."""
import re

_DIVIDE = {
    2: {10768, 10769, 19792, 19793, 19794, 24828},
    3: {709, 710, 2908, 2909, 16304, 16305, 24157, 25850, 25851, 32261, 32262, 32263, 40252, 40253},
    4: {50985, 50987},
    5: {3627, 7553, 7554, 8093, 8094, 18218, 18219, 23598, 23599, 23600, 54679, 54680},
}
_SUPPORT = {26202, 26203, 35519, 35522, 45524, 45528, 49965, 49969, 66683, 66686, 66689, 66690, 68880}


def select(row, card):
    i = int(row["id"])
    t = row["comment"].lower().replace("’", "'")
    if i in _SUPPORT or t.startswith(("if a spell with support has other abilities", "support can target a creature", "you can't put more than one +1/+1 counter on any one target using the support")):
        return "support"
    if t.startswith(("bolster itself doesn't target", "you determine which creature to put counters on as the spell or ability that instructs you to bolster")):
        if row["card"] != "Gleam of Authority":
            n = re.search(r"\bbolster (\d+|X)\b", card.get("oracle_text", ""), re.I)
            if n:
                return "bolster:" + (n[1] if n[1].isdigit() else "1")
    if i == 64041:
        return "bolster:1"
    if i in {1155,6312,7427,7823,8394,10755,10757,28571,31333,34713,38366,41150,51475,55019,65753}:
        return "untargeted"
    if i in {2983,7744,27095}:
        return "hexproof"
    if i in {50391,50392}:
        return "everything"
    if i in {9631,58492,73104}:
        return "opponent"
    for n, ids in _DIVIDE.items():
        if i in ids:
            return f"divide:{n}"
