"""Type-changing Licids, Mirage instant enchantments and Illusionary Mask."""


def select(row, card):
    name = row["card"]
    text = row["comment"]
    if name.endswith(" Licid"):
        if text.startswith("If a spell that can target enchantments but not creatures"):
            return "clear"
        if text.startswith("Paying the cost to end the effect is a special action"):
            return "special"
        if text.startswith(("It becomes an Enchantment - Aura", "When the activated ability resolves, Transmogrifying Licid")):
            return "types"
        if text.startswith("The enchanted creature gains the artifact type"):
            return "artifact"
        if text.startswith("If the permanent it is on was only a creature"):
            return "expire"
    if name == "Devout Harpist" and "Licids" in text:
        return "harpist"
    if text.startswith("The sacrifice occurs only if you cast it using its own ability."):
        return "flash"
    if name == "Illusionary Mask":
        for prefix, key in (
            ("Only the controller", "private"), ("The creature enters face down", "enter"),
            ('The creature\'s "enters"', "flip"), ("Both the amount and types", "cost"),
            ("Illusionary Mask's ability will continue", "leave"),
            ("The effect that turns it face-up", "replace"), ("While the creature card", "blank"),
            ("You actually cast", "counter"), ("You can turn a face-down", "morph"),
            ("You may look at", "peek"), ("You may not turn", "manual"),
        ):
            if text.startswith(prefix):
                return "mask:" + key
