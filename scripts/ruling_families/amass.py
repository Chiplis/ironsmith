"""Select shared amass and Ring keyword rulings plus named interaction probes."""

import re


def select(row, card):
    text = row["comment"].lower().replace("’", "'")
    if not any(w in text for w in ("amass", "army", "ring-bearer", "ring tempts", "ring can tempt")):
        return None
    # When the actual subject has a simple entry trigger, exercise it too.
    oracle = card.get("oracle_text", "").lower()
    if text.startswith("to amass ") and (m := re.search(
        r"^when this creature enters, amass (zombie|orc|goblin)s (\d+)\.", oracle, re.M
    )):
        return f"etb_{m[1]}_{m[2]}"
    if text.startswith("each time the ring tempts you, you must choose") and re.search(
        r"^when this creature enters, the ring tempts you\.", oracle, re.M
    ):
        return "etb_ring"
    for prefix, scenario in (
        ("if the creature you choose as your ring-bearer was already your ring-bearer", "ring_repeat"),
        ("the ring can tempt you even if you don't control a creature", "ring_empty"),
        ("as the ring tempts you, you get an emblem named the ring", "ring_level"),
        ("each player can have only one emblem named the ring", "ring_unique"),
        ("each time the ring tempts you, you must choose a creature", "ring_mandatory"),
        ("call of the ring's last ability will trigger any time", "ring_call"),
        ("if the ring tempts you but you can't choose a creature as your ring-bearer (probably because you control no creatures), call of the ring", "ring_call"),
        ('some cards refer to the "amassed army."', "tagged"),
        ("if you control bard, king of dale and create an army token", "bard"),
        ("mauhúr's last ability applies to counters placed on army tokens", "mauhur"),
        ("if you choose a value of 0 for x while you control a non-orc army", "assault"),
        ("if you choose a value of 0 for x while you don't control an army", "assault"),
        ("you may cast bleeding edge without choosing a target creature", "bleeding"),
        ("you still amass 1 even if that player has no nonland cards", "toll"),
        ("you draw two cards and amass x all while commence the endgame", "commence"),
    ):
        if text.startswith(prefix):
            if scenario == "tagged":
                m = re.search(r"\bamass (zombie|orc|goblin|sliver)s\b", oracle)
                if m:
                    return f"tagged_{m[1]}"
            return scenario
    if text.startswith("amass orcs works the same way, except you create"):
        return "mix_goblin" if "goblin" in text else "mix_zombie"
    if text.startswith("amass zombies works the same way, except you create"):
        return "mix_zombie"
    if text.startswith("amass abilities are now written as") and "amass zombies" in text:
        return "default_zombie"
    for prefix, scenario in (
        ("in the rare case that you control multiple army creatures", "choose"),
        ("if you don't control an army, the", "entry"),
        ("to amass ", "create"),
        ("some spells and abilities that amass", "illegal"),
    ):
        if text.startswith(prefix):
            match = re.search(r"\b(orc|zombie|goblin|sliver)s?\b", text)
            if match:
                return f"{scenario}_{match.group(1)}"
    return None
