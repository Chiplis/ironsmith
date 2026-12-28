"""Equipment ETB, attachment restrictions and umbra armor replacements."""


def select(row, card):
    t = row["comment"].lower().translate(str.maketrans("’“”", "'\"\""))
    name = row["card"]
    text = card.get("oracle_text", "").lower()
    if "equipment" in card.get("type_line", "").lower():
        for keyword, kind in (("job select", "hero"), ("for mirrodin!", "rebel"), ("living weapon", "germ")):
            if keyword not in text:
                continue
            subject = t.replace("phyrexian germ", "germ")
            if subject.startswith(("the hero token enters", "the rebel enters the battlefield", "the germ token enters")):
                return f"{kind}:entry"
            if subject.startswith(("if the job select ability causes two hero tokens", "if the ability causes two rebel tokens", "if the living weapon trigger causes two germs")):
                return f"{kind}:double"
            if subject.startswith(("if the hero token is destroyed", "if the rebel is destroyed", "if the germ token is destroyed")):
                return f"{kind}:destroy"
            if subject.startswith(("you may pay the equipment's equip cost as normal to move it from the hero", "like other equipment, each equipment with living weapon has an equip cost")):
                return f"{kind}:move"
        if "reconfigure" in text:
            if t.startswith("if a permanent with reconfigure is somehow still a creature after"):
                return "reconfigure:animate"
            if t.startswith("if an equipment with reconfigure somehow loses its abilities"):
                return "reconfigure:lose"
            if t.startswith("although it causes an equipment to become attached to a creature, reconfigure"):
                return "reconfigure:timing"
    if "umbra armor" not in text:
        return
    for start, key in (
        ("if a creature enchanted with an aura that has umbra armor would be destroyed by multiple", "both_sbas"),
        ('if a spell or ability says that it would "destroy" a creature enchanted with an aura that has umbra armor', "cause"),
        ("if a spell or ability would destroy both an aura with umbra armor", "simultaneous"),
        ('some printings of this card refer to the ability "totem armor"', "destroy"),
        ("if an aura with umbra armor is itself enchanted by another aura with umbra armor", "chain"),
        ("umbra mystic grants umbra armor to auras", "control"),
        ("multiple instances of umbra armor on the same aura", "redundant"),
    ):
        if t.startswith(start):
            return f"armor:{key}"
    # Enchant modified creature, Mask creation and a grantor aren't the
    # enchant-creature scenarios already selected by the roles family.
    if name in {"Lion Umbra", "Estrid, the Masked", "Umbra Mystic"}:
        for start, key in (
            ("if a creature enchanted with an aura that has umbra armor has indestructible", "indestructible"),
            ("if a creature you control is enchanted with multiple auras that have umbra armor", "multiple"),
            ("umbra armor has no effect if the enchanted creature is put into a graveyard", "sacrifice"),
            ("umbra armor's effect is applied no matter why", "lethal"),
            ("umbra armor's effect is mandatory", "destroy"),
            ("umbra armor's effect is not regeneration", "combat"),
        ):
            if t.startswith(start):
                return f"armor:{key}"
