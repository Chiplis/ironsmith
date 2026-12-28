"""Modal announcements, Dilemma events, bound costs and copying."""
import re


def select(row,card):
    t=row["comment"].lower().replace("’","'").replace("“",'"').replace("”",'"')
    n=row["card"]
    oracle=card.get("oracle_text","").lower()
    cost=''.join(re.findall(r'\{([0-9wubrg])\}',card.get('mana_cost','').lower()))
    if t.startswith(("an ability that triggers whenever a player faces a dilemma",
                     "as long as you choose one or more modes for a spell or ability, you've faced",
                     "if a player chooses more than one mode for a spell or ability, that player still faced",
                     "if a player chooses no modes for a spell or ability, the player did not face")):
        return "dilemma"
    if "tiered" in t and "tiered" in oracle:
        if t.startswith(("you choose the mode as you cast", "you must choose exactly one of the listed modes")):
            return "tier:"+cost
        if t.startswith("if an effect allows you to cast a spell with tiered"):
            return "free:"+cost
    if n.startswith("Season of "):
        if t.startswith(("you don't have to choose modes that add up","if a season is copied,")):
            return "season:"+cost
        if t.startswith("if all targets for the chosen modes become illegal before the season"):
            return ("" if n=="Season of the Burrow" else "shared:")+"burrow"
    if n in {"Atarka's Command","Kolaghan's Command","Silumgar's Command","Ojutai's Command","Dromoka's Command"}:
        if t.startswith(("you choose the two modes as you cast", "you can choose a mode only if you can choose legal targets")):
            return "command:"+cost
        if t.startswith("if all targets for the chosen modes become illegal before the command"):
            return ("" if n=="Ojutai's Command" else "shared:")+"ojutai"
    if t.startswith(("if two of the chosen modes of an escalate spell target a creature",)):
        if n in {"Borrowed Malevolence","Borrowed Hostility"}:
            return "escalate:"+cost
        return "shared:escalate:b"
    if t.startswith("if a mode requires a target, you can select that mode only if") and "each time you select" in t:
        return "shared:repeat"
    if t.startswith(("any choices made when the spell resolves won't have", "any choices made as a spell resolves won't have",
                     "any choices made when a spell resolves won't have", "any choices made as the spell resolves won't have")):
        return "shared:independent"
    if t.startswith(("if the spell that's copied is modal", "if the spell is modal (that is,", "if the copied spell is modal (that is,")) and "same mode" in t:
        return "shared:modal"
    if t.startswith(("whether or not you control a commander is determined only once, as you choose",
                     "once you've chosen both modes for the spell, it doesn't matter whether you continue to control a commander")):
        if n in {"Akroma's Will","Jeska's Will"}:
            return "will:"+cost
        return "shared:will:2r"
