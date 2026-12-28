"""Copy instructions before, during and following resolution."""
def select(row,card):
    n=row["card"]
    t=row["comment"].lower().replace("’","'").replace("“",'"').replace("”",'"')
    if "cop" not in t:
        return None
    if t.startswith(("if the spell has damage divided as it was cast","if the spell that's copied has damage divided as it was cast","if the copied spell has damage divided as it was cast")) and "division can't be changed" in t:
        return "shared:division"
    if t.startswith(("you choose whether to make a copy as the demonstrate","if you copy a spell with demonstrate,",
                     "if you cast the spell and choose not to copy it,","this means that if you cast a spell with demonstrate",
                     "if you cast a spell with demonstrate and both you and an opponent copy it",
                     "if the spell requires targets, you choose the target of the original spell")) and "demonstrate" in card.get("oracle_text","").lower():
        if t.startswith("if the spell requires targets"):
            return "retarget" if n in {"Excavation Technique","Replication Technique","Healing Technique","Transforming Flourish"} else "shared:retarget"
        return "demonstrate" if card.get("oracle_text","").lower().startswith("demonstrate") else "shared:demonstrate"
    if t.startswith(("you cast the copy while","if you don't want to cast the copy, you can choose not to")):
        if n in {"Isochron Scepter","Shiko, Paragon of the Way","Arcane Proxy","Kaervek, the Punisher","Narset, Enlightened Exile","Reenact the Crime","Reversal of Fortune"}:
            return "cast"
        return "shared:cast"
    if t.startswith("if a spell or ability allows you to copy a spell on the stack") and "paradox" in t:
        if n not in {"Impending Flux","Surge of Brilliance","Osgood, Operation Double"}:
            return "paradox"
    if t.startswith("if you cast a copy of a card that's a certain color, the appropriate staff"):
        return "staff"
    if t.startswith("if a copy of a spell is returned to its owner's hand"):
        return "bounce"
    if t.startswith("copying a loyalty ability"):
        return "shared:loyalty"
    if t.startswith(("if the activated ability's cost contains a choice","you can't choose to pay any activation costs for the copy")):
        return "shared:sacrifice"
    if t.startswith("any choices made when the ability resolves won't have been made yet"):
        return "shared:independent"
    if t.startswith("if the ability is modal") and ("the mode is copied" in t or "same mode" in t):
        return "shared:modal"
    if t.startswith("the copy will have the same targets as the ability it's copying unless you choose new ones"):
        return "shared:target"
    if t.startswith("if you create a copy of a spell on the stack and target a creature you control with a valiant"):
        return "valiant"
    if t.startswith('if you copy a "mastery" spell and the alternative cost was paid'):
        return "mastery"
