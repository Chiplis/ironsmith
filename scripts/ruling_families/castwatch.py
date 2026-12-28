"""Cast-trigger lifetime, targeting and event classification.

The spellclone family owns on-stack copies and retargeting. Here the copied
card is cast out of exile, or the target slots belong to the initial cast.
"""

import re

_TIMING = re.compile(
    r"(?:resolves?|will resolve) before (?:the|that) (?:\w+ )?spell (?:that )?(?:caused|causes)"
)
_WATCH = re.compile(
    r"whenever (you|a player|an opponent) casts? "
    r"(?:an? )?(noncreature|instant or sorcery|artifact or enchantment|"
    r"artifact|enchantment|creature|historic|nonartifact|nonland|"
    r"instant|sorcery|legendary|multicolored|colorless|dragon|elf|wizard|"
    r"red|green|white|blue|black)? ?spell,"
)


def select(row, card):
    r = row["comment"].lower().strip().translate(str.maketrans("’“”", '\'""'))
    if not any(
        x in r
        for x in ("spell", "magecraft", "heroic", "prowess", "historic", "flurry")
    ):
        return None
    face = (card.get("card_faces") or [card])[0]
    text = face.get("oracle_text", "").lower()
    if (
        r.startswith("heroic abilities will ")
        and "heroic" in text
        and "Creature" in face["type_line"]
    ):
        if "only once per spell" in r:
            return "heroic_once"
        if "resolve before" in r:
            return "heroic_order"
    if (
        re.search(r"(?:^|, )prowess\b", text, flags=re.M)
        and "Creature" in face["type_line"]
    ):
        if r.startswith("any spell you cast that doesn't have the type creature"):
            return "prowess_types"
        if r.startswith(("prowess goes on the stack", "once it triggers, prowess")):
            return "prowess_order"
    if "magecraft" in text and "whenever you cast or copy" in text:
        if r.startswith(
            "some effects instruct you to copy an instant or sorcery card in a zone other than the stack"
        ):
            return "magecraft_exile"
        if r.startswith("for example, if you control archmage emeritus and cast"):
            return "shared:archmage"
    if r.startswith(
        (
            "a card, spell, or permanent is historic if",
            "a spell is historic if",
            'an ability that triggers "whenever you cast a historic spell"',
            'some abilities trigger "whenever you cast a historic spell',
            'lands are never cast, so abilities that trigger "whenever you cast a historic spell',
        )
    ):
        return (
            "historic"
            if "whenever you cast a historic spell," in text
            else "shared:historic"
        )
    if "whenever you cast your second spell each turn" in text and r.startswith(
        (
            "the triggered ability can trigger only once each turn",
            "the triggered ability triggers only if",
            "spells that were cast before",
            "spells you cast before",
        )
    ):
        return "second"
    if r.startswith("the extort ability resolves before") and re.search(
        r"^extort\b", text, re.M
    ):
        return "timing:you:any"
    if r.startswith("a repartee ability resolves before") and "repartee" in text:
        return "timing:you:target"
    if not _TIMING.search(r):
        return None
    # These require a granted ability, a special zone, or extra cast conditions
    # (increment, kicker, named types, etc.). Exercise timing independently.
    if row["card"] in {
        "Ambitious Augmenter", "Ancient Cellarspawn", "Berta, Wise Extrapolator",
        "Bloodstone Goblin", "Chandra, Torch of Defiance", "Cuboid Colony",
        "Fractal Tender", "Glademuse", "Hallar, the Firefletcher", "Hungry Graffalon",
        "Kaito, Cunning Infiltrator", "Leader's Talent", "Pensive Professor",
        "Season of the Bold", "Tester of the Tangential", "Textbook Tabulator",
        "Tokka & Rahzar, Terrible Twos", "Topiary Lecturer", "Type-03 Borg Vessel",
        "Vengevine", "Black Mage's Rod", "Blazing Bomb", "Narset of the Ancient Way",
        "Prompto Argentum", "Red Mage's Rapier", "Sahagin", "Shambling Cie'th",
        "The Emperor of Palamecia // The Lord Master of Hell", "The Prima Vista",
        "Ultros, Obnoxious Octopus", "Mirrodin Besieged", "Uthros Research Craft",
        "Pollywog Symbiote", "Ral, Izzet Viceroy", "Scourge of the Skyclaves",
    }:
        return "shared:ordinary"
    if "when you cast this spell," in text:
        return "timing:you:self"
    found = _WATCH.search(text)
    if found and "create" not in text[: found.start()].split("\n")[-1]:
        player = "them" if found[1] == "an opponent" else "you"
        return "timing:" + player + ":" + (found[2] or "any").replace(" ", "_")
    if r.startswith(
        (
            "an ability that triggers when a player casts a spell resolves",
            "an ability that triggers when you cast a spell resolves",
        )
    ):
        return "shared:ordinary"
    return None
