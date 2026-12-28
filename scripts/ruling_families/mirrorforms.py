"""Permanent copy effects involving entry, combat, or a second copy."""
ROWS = {
    "Mirror of the Forebears": range(42618, 42628),
    "Identity Thief": range(32214, 32222),
    "Estrid's Invocation": (21443, 21445, 21449, 21450, 21451, 21452),
    "Essence of the Wild": (21433, 21434, 21435, 21436, 21437, 21439, 21440),
    "Unstable Shapeshifter": range(71606, 71612),
    "Cryptoplasm": (14390, 14392, 14393),
    "Mirrorweave": (42701, 42702, 42704, 42705, 42706),
    "Nascent Metamorph": (44567, 44569, 44570, 44571, 44572),
    "The Ever-Changing 'Dane": range(66864, 66868),
    "Cemetery Puca": (10477, 10480),
    "Fleeting Reflection": (24348, 24349, 24351, 24352, 24354),
    "Permeating Mass": range(48498, 48503),
}


def select(row, card):
    name = row["card"]
    if row["id"] in ROWS.get(name, ()):
        return name.split()[0].lower().strip("'")
