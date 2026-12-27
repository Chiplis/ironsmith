"""Life-event observers, replacement effects and combat lifelink."""

import re


def select(row, card):
    text = row["comment"].lower().replace("’", "'")
    name = row["card"]
    oracle = card.get("oracle_text", "").lower()
    if "creature" in card["type_line"].lower() and card.get("power", "").isdigit():
        if text.startswith(
            "any other effects of that damage, such as life gain from lifelink"
        ):
            toxic = re.search(r"(?:^|, )toxic (\d+)", oracle, re.M)
            if toxic:
                return "toxic:" + toxic[1]
        if text.startswith(
            "damage from a source with infect is damage in all respects"
        ):
            if re.search(r"(?:^|, )infect\b", oracle, re.M):
                return "infect"

    if "multiple instances of lifelink" in text:
        front = (card.get("card_faces") or [card])[0]["oracle_text"].lower()
        if (
            "enchanted creature" in front
            and "has lifelink" in front
            or name == "Behemoth Sledge"
        ):
            return "redundant:attach"
        if front.startswith(("target creature gets", "untap target creature")):
            return "redundant:spell"
        if name in {"Tenacity", "Titanic Ultimatum", "Azorius Charm"}:
            return "redundant:team"
        if name in {
            "Alabaster Mage",
            "Attended Healer",
            "Heliod, Sun-Crowned",
            "Jerren, Corrupted Bishop // Ormendahl, the Corrupter",
            "Jorubai Murk Lurker",
            "Vizkopa Guildmage",
        }:
            return "redundant:activated"
        if name in {
            "Arctic Aven",
            "Brightling",
            "Paragon of the Amesha",
            "Prakhata Pillar-Bug",
            "Resolute Rider",
            "Stonefare Crocodile",
        }:
            return "redundant:self"
        if name in {
            "Archon of Sun's Grace",
            "Lyra Dawnbringer",
            "Regal Caracal",
            "Sorin, Vengeful Bloodlord",
        }:
            return "redundant:static"
    if "life" not in text or text.startswith("you may only pay"):
        return None
    if name == "Valentin, Dean of the Vein // Lisette, Dean of the Root":
        watcher = "back"
    elif name == "Ajani, Strength of the Pride":
        watcher = "pridemate"
    elif name in {"Light of Promise", "Sunbond"}:
        watcher = "aura"
    elif name == "Cleric Class":
        watcher = "class"
    elif name == "Dr. Beverly Crusher":
        watcher = "twice"
    elif name == "Kavu Predator":
        watcher = "opponent"
    elif "if you would gain life, you gain that much life plus 1 instead" in oracle:
        watcher = "bonus"
    elif "if you would gain life, you gain twice that much life instead" in oracle:
        watcher = "double"
    elif "whenever you gain life for the first time each turn" in oracle:
        watcher = "first"
    elif (
        "whenever you gain life," in oracle
        or "whenever you gain life during your turn" in oracle
    ):
        watcher = "gain"
    elif name == "Wax-Wane Witness":
        watcher = "swing"
    else:
        return None

    if "lifelink dealing combat damage" in text and "two creatures" in text:
        return "combat:" + watcher
    if "two-headed giant" in text and (
        "life gained by your teammate won't cause" in text
        or "teammate gains life" in text
        and "will have no effect" in text
    ):
        return "team:" + watcher
    if "gain that much life plus 2" in text and watcher == "bonus":
        return "stack:bonus"
    if "before the permanent with that ability" in text and watcher == "first":
        return "prior:first"
    if (
        "life is gained as one event" in text
        or "life is gained or lost as one event" in text
        or re.search(r"(?:once|twice) (?:for|to) each life[ -]gain(?:ing)? event", text)
    ):
        return "event:" + watcher
    return None
