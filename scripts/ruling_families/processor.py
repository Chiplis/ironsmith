"""Processors, exile costs, graveyard identity, and historical descent."""
import re

_CARDS = {
    "Blight Herder": "cast2", "Ruin Processor": "cast1",
    "Ulamog's Despoiler": "entry2", "Ulamog's Nullifier": "nullify2",
    "Murk Strider": "bounce1", "Wasteland Strangler": "weaken1",
    "Ulamog's Reclaimer": "return1", "Mind Raker": "discard1",
    "Oracle of Dust": "loot1", "Cryptic Cruiser": "tap1", "Void Attendant": "token1",
    "Processor Assault": "cost1",
}
_GODS = {"God-Eternal Kefnet", "God-Eternal Oketra", "God-Eternal Rhonas", "Ilharg, the Raze-Boar"}
_UNIQUE = {
    "Aven Heartstabber": {4532: "values"},
    "Sanguine Spy": {56039: "values"},
    "Squirming Emergence": {62176: "squirm", 62178: "squirm"},
    "Starving Revenant": {62490: "surveil", 62491: "surveil"},
    "The Ancient One": {66488: "attack", 66490: "reflexive"},
    "Astral Slide": {4030: "slide"},
    "Bomat Courier": {7697: "courier"},
    "Living Death": {39226: "living"},
    "Living End": {39228: "living"},
    "Leyline of the Void": {38601: "leyline"},
}


def select(row, card):
    n = row["card"]
    t = row["comment"].lower().replace("’", "'")
    if n in _CARDS:
        kind = _CARDS[n]
        if t.startswith("if a replacement effect will cause cards"):
            return "replace:" + kind
        if t.startswith("if a spell or ability requires that you put more than one exiled card"):
            return "owners:" + kind
        if n == "Processor Assault" and t.startswith(("you must put exactly one", "players can respond")):
            return "exact:cost1"
    if n in _GODS:
        for prefix, key in [
            ("if an effect exiles the god and immediately", "blink"),
            ("if one of these gods leaves the graveyard", "other"),
            ("if the god's owner has two or fewer", "bottom"),
            ("if you control another player's god", "stolen"),
        ]:
            if t.startswith(prefix):
                return "god:" + key
    if t.startswith("in either case, it doesn't matter if those cards are still"):
        text = (card.get("card_faces") or [card])[0].get("oracle_text", "").lower()
        if "descended this turn" in text and "end step" in text:
            return "descend"
    if "five or more mana values among cards" in t and n in {
        "Aven Heartstabber", "Snooping Newsie", "Syndicate Infiltrator", "Tainted Indulgence",
        "Sanguine Spy", "Graveyard Shift", "Sewer Crocodile",
    }:
        return "values"
    if t.startswith(("you must exile exactly one creature card from your graveyard",
                     "players can only respond once this spell has been cast")) and "creature card" in t:
        if "exile a creature card from your graveyard" in card.get("oracle_text", "").lower():
            return "skaab:" + "".join(re.findall(r"\{(.*?)\}", card["mana_cost"])).lower()
    if t.startswith("exiling the soul from your graveyard"):
        cost = next(line for line in card["oracle_text"].splitlines() if "from your graveyard:" in line)
        return "soul:" + "".join(re.findall(r"\{(.*?)\}", cost.split(":")[0])).lower()
    if t.startswith("an implement's last ability triggers no matter why"):
        return "implement"
    if t.startswith("does not exile other cards of the same name that are on the battlefield"):
        return "same-name"
    if t.startswith(("if a beacon is countered", "if this spell doesn't resolve, none of its effects occur. in particular, it will go to the graveyard")):
        return "counter"
    if t.startswith("this card won't be put into your graveyard until after it's finished resolving") and n != "Temporal Cascade":
        return "shuffle"
    return _UNIQUE.get(n, {}).get(row["id"])
