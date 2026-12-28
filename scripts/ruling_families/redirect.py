"""Resolution-time target changes, including distinctions in target cardinality."""
_SINGLE = {"Deflection", "Misdirection", "Imp's Mischief", "Shunt", "Bolt Bend",
           "Swerve", "Ricochet Trap", "Return the Favor", "Willbender",
           "Untimely Malfunction", "Torchling"}
_KEYS = {
    "Swerve": {64606:"aura"},
    "Bolt Bend": {7661:"late"},
    "Return the Favor": {53607:"copy",53614:"copy",53615:"copy"},
    "Mizzium Meddler": {42974:"gone",42975:"unfit",42976:"one",42977:"related",
                        42978:"slot",42979:"unfit",42980:"one"},
    "Spellskite": {61421:"gone",61422:"one",61423:"one",61424:"related",
                   61425:"slot",61426:"unfit"},
    "Redirect": {52744:"modal",52745:"cancel",52746:"aura",52747:"division"},
    "Torchling": {69175:"only",69177:"late"},
    "Insidious Will": {33275:"division",33278:"both"},
    "Boltbender": dict.fromkeys([7676,7677,7678],"division"),
    "Deflecting Swat": dict.fromkeys([16283,16284,16285],"division"),
    "Display of Power": {17398:"copy"},
    "Stella Lee, Wild Card": {62649:"copy"},
}
def select(row,card):
    name=row["card"]
    key=_KEYS.get(name,{}).get(row["id"])
    if key:
        return key
    t=row["comment"].lower().replace("’","'")
    if name in _SINGLE:
        if t.startswith(("if a spell targets multiple things", "if a spell or ability targets multiple things")):
            return "multiple"
        if t.startswith(("if a spell targets the same", "if a spell or ability targets the same")):
            return "repeated"
        if "target itself" in t or "spell that targets a spell on the stack" in t or t.startswith("you can choose to make a spell on the stack"):
            return "cancel"
        if t.startswith("the target of a spell that targets another spell"):
            return "above"
        if t.startswith("once the spell resolves, the new target"):
            return "trigger"
        if t.startswith(("if there is no other legal target", "this does not check if the current target", "this only targets the spell", "you choose the spell to target", "you don't choose the new target")) or "targets only the spell whose target" in t:
            return "late"
