"""Spells that targeted a creature as cast and celebration timing."""
def select(row, card):
    t = row["comment"]
    name = row["card"]
    if t.startswith("It doesn't matter if the creature or creatures targeted by the spell that caused the repartee ability") and "Repartee" in card.get("oracle_text", ""):
        return "repartee"
    if name == "Goddric, Cloaked Reveler":
        if t.startswith("Goddric's activated ability affects only Dragons"):
            return "dragons"
        if t.startswith("If an effect causes Goddric to lose all abilities"):
            return "lose"
    if name in ("Armory Mice", "Ash, Party Crasher", "Belligerent of the Ball", "Bespoke Battlegarb", "Gallant Pie-Wielder", "Goddric, Cloaked Reveler", "Grand Ball Guest", "Lady of Laughter", "Pests of Honor", "Raging Battle Mouse", "Tuinvale Guide"):
        if t.startswith("Others are static abilities that give creatures abilities or power and toughness increases"):
            return "static"
        if t.startswith("Some celebration abilities trigger at specific parts of the turn") and "Celebration — At " not in card.get("oracle_text", ""):
            return "trigger"
    if name == "Season of Growth" and t.startswith("Season of Growth’s last ability triggers when you cast a spell that has multiple"):
        return "season"
    if name == "Swarm Shambler" and t.startswith("If a spell targets a creature you control with a +1/+1 counter"):
        return "swarm"
    if name == "Balmor, Battlemage Captain" and t.startswith("Balmor's last ability affects only creatures"):
        return "balmor"
    if name in ("Ivy, Gleeful Spellthief", "Mirrorwing Dragon", "Zada, Hedron Grinder", "Beamsplitter Mage"):
        for phrase, key in (
            ("leaves the battlefield or becomes an illegal target", "left"),
            ("If you don’t control another creature the spell could target", "alone"),
            ("If Ivy, Gleeful Spellthief isn't a legal target", "shroud"),
            ("couldn't be targeted by the original spell", "shroud"),
            ("has multiple targets", "twice"),
            ("ability triggers whenever", "only"),
            ("The copy is created even if", "countered"),
            ("created on the stack, so", "notcast"),
            ("The copies are only created targeting creatures", "controller"),
        ):
            if phrase in t:
                return "copy:" + key
    if name == "Feather, the Redeemed":
        if t.startswith("If Feather is still on the battlefield"):
            return "feather:gone"
        if t.startswith("If an instant or sorcery spell you cast that targets your creature doesn't resolve"):
            return "feather:countered"
        if t.startswith("The spell may have any other targets"):
            return "feather:multi"
