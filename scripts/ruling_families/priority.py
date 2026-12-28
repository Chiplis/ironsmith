"""Stack interaction, targetability, and timing after resolution."""
import re


# IDs distinguish closely related clauses about the same counterspell.
RESPONSES = {
    "gain": {201}, "offer": {2066}, "draw": {7766,13180,21862,53053,61345},
    "mill4": {13548}, "mill3": {16987,67940}, "life2": {13559,34329},
    "life3": {50789}, "power": {21386}, "still": {17460},
    "self_bottom": {61325}, "their_token": {63370,64511},
    "our_token": {26104,31530}, "treasures": {61347}, "ooze": {44199},
}
MOVES = {
    "hand": {22475,53239,59398,71612}, "exile": {42277,63710},
    "library": {762,12528,20700}, "enter_hand": {72648,72651},
    "enter_exile": {30,3824,4548,60264,61332}, "enter_library": {63584},
}
SPECIAL = {2408:"renewal", 2461:"animate", 34845:"herd", 26540:"wings",
           26541:"repeat_wings", 26542:"control_wings",
           71817:"illegal", 67944:"illegal_player", 68328:"grant"}
PROTECT = {"Chimil, the Inner Sun", "Cunning Nightbonder", "Destiny Spinner",
           "Prowling Serpopard", "Rhythm of the Wild", "Surrak Dragonclaw", "Thryx, the Sudden Storm",
           "Hexing Squelcher", "Allosaurus Shepherd", "Sphinx of the Final Word", "Veil of Summer"}
SELF_CAST = {"Breaker of Creation", "Drowner of Truth", "Eldrazi Repurposer", "Nulldrifter",
             "Petrifying Meddler", "Spawn-Gang Commander", "Titans' Vanguard", "Emrakul, the World Anew"}


def select(row, card):
    f = (card.get("card_faces") or [card])[0]
    t = f.get("oracle_text", "").lower()
    r = row["comment"].lower().replace("’", "'")
    i = row["id"]
    name = f["name"]
    if i in SPECIAL:
        return SPECIAL[i]
    for k, ids in RESPONSES.items():
        if i in ids:
            return "counter:" + k
    for k, ids in MOVES.items():
        if i in ids:
            return "move:" + k
    if r.startswith(("a spell or ability that counters spells can still target",
                     "counterspells can be cast that target it", "side-effects of spells that would counter this card")):
        if name in PROTECT:
            return "grant"
        if "this spell can't be countered" in t:
            return "printed"
    if r.startswith(("it changes into a creature even if the spell is countered", "changes into a creature even if the spell is countered")):
        ty = re.search(r"an opponent casts an? (?:(creature|artifact|enchantment|instant) )?spell", t)
        if ty:
            return "animate_cast:" + (ty[1] or "creature")
    if name in SELF_CAST and "triggered ability will resolve before" in r and "countered" in r:
        return "cast_trigger"
    if "resolves before the spell that caused it to trigger" in r and "countered" in r:
        if name in {"Brineborn Cutthroat", "Mold Adder", "Skulking Ghost", "Gossamer Phantasm",
                    "Tenth District Legionnaire", "Gnarlback Rhino", "Season of Growth",
                    "Sram, Senior Edificer", "Leyline of Combustion", "Mindsparker", "Bonecrusher Giant",
                    "Interplanar Beacon"}:
            return "watch"
    if i in {28862,28863,28864,42365}:
        return "priority:" + ("2" if i == 42365 else "r")
