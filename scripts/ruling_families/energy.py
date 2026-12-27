"""General energy rulings recur on cards with quite different energy abilities."""
import re


def select(row, card):
    text = row["comment"].translate(str.maketrans("’“”", "'\"\""))
    oracle = card.get("oracle_text") or (card.get("card_faces") or [{}])[0].get("oracle_text", "")
    if "{E}" not in oracle:
        return None
    if text == "{E} is the energy symbol. It represents one energy counter.":
        key = "unit"
    elif text.startswith("Energy counters are a kind of counter that a player may have."):
        key = "holder"
    elif text.startswith("Energy counters aren't mana. They don't go away as steps"):
        key = "persist"
    elif text.startswith("If an effect says you get one or more {E}, you get that many energy counters."):
        key = "payment"
    elif text.startswith(('If a spell or ability with one or more targets states that you "may pay" some amount of {E}',
                          'Some spells and abilities that give you {E} may require targets.',
                          'Some spells and abilities which give you {E} or say you "may pay" some amount of {E}')):
        key = "target"
    elif text.startswith(('Some triggered abilities state that you "may pay" a certain amount of {E}.',
                          'Some spells and abilities say that you "may pay" a certain amount of {E}.')):
        key = "once"
    elif text.startswith(('Some triggered abilities that state that you "may pay" a certain amount of {E} describe',
                          'Some spells and abilities say that you "may pay" a certain amount of {E}, then describes')):
        key = "timing"
    elif row["card"] == "Aether Refinery" and text.startswith("If you control two Aether Refineries"):
        return "refineries"
    elif row["card"] in ("Die Young", "Harnessed Lightning", "Galvanic Discharge") and text.startswith(
            ("If the target creature becomes an illegal target,", "You choose the target creature as you cast", "You may pay zero {E}.")):
        key = "target"
    else:
        return None

    # Encode the expected award independently of the runtime's interpretation.
    match = re.search(r"^When this (?:creature|artifact|Vehicle|Equipment|enchantment|land) enters, you get ((?:\{E\})+)(?: \([^)]*\))?\.$", oracle, re.M)
    if match:
        return f"{key}:entry{match[1].count('{E}')}"
    if key == "target" and row["card"] in ("Die Young", "Harnessed Lightning", "Galvanic Discharge"):
        return "target:spell"
    return f"{key}:shared"
