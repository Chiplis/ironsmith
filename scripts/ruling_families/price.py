"""Generic cost ordering, floor, and Phyrexian mana announcements."""
import re

from . import totalcost


def select(row, card):
    text = row["comment"].replace("’", "'").lower()
    front = card["card_faces"][0] if card.get("card_faces") else card
    cost = front.get("mana_cost", "")
    oracle = front.get("oracle_text", "")
    name = front["name"]
    if "/P}" in cost:
        if text.startswith("phyrexian mana is not a new color.") or text.startswith("phyrexian is not a color nor a type of mana"):
            return "pool"
        if text == "if you're at 1 life or less, you can't pay 2 life.":
            return "life"
        if text.startswith("as you cast a spell or activate an activated ability with one or more phyrexian"):
            return "announce"
    if text.startswith("the kaldheim set doesn't have any cards with mana costs that include {s}"):
        return "shared:snow"
    if text.startswith("several cards have a cost reduction based on the number of creatures in your party.") and "in your party" in oracle:
        return "party"
    if text.startswith("effects that increase or reduce the cost to cast a trap will apply") or (
        text.startswith("effects that increase or reduce the cost to cast this card will apply") and name.endswith("Borderpost")
    ):
        return "both"
    if text.startswith("effects that cause you to pay more or less to cast a spell will cause you to pay that much more or less while casting it for its evoke cost"):
        return "both"
    if not (text.startswith(("to determine the total cost of a spell,", "to determine a spell's total cost,", "to determine the total cost of a creature spell,")) and "add any cost increases" in text and "then apply any cost reductions" in text and "mana value" in text):
        if not text.startswith(("if there are additional costs to cast a spell,", "the cost reduction can apply to alternative costs", "the ability doesn't change the mana cost or mana value", "if a spell you cast has {x} in its mana cost, you choose the value of x", "the ability can't reduce the amount of colored mana", "effects that reduce the generic mana cost of a spell")):
            return None
    if totalcost.select(row, card):
        return None
    if "more than meets the eye cost" in text and "More Than Meets the Eye" in oracle:
        return "both"
    if "evoke cost" in text and oracle.startswith("Evoke"):
        return "both"
    if "flashback cost" in text and re.search(r"^Flashback[ —]", oracle, re.M):
        return "both"
    if any(word in text and keyword in oracle for word, keyword in (("madness cost","Madness "), ("miracle cost","Miracle "), ("harmonize cost","Harmonize "))) and not card.get("card_faces"):
        return "both"
    if "this spell costs" in oracle.lower() and cost:
        return "self"
    if "such as kicker" in text and re.search(r"^(?:Multi)?[Kk]icker[ —]", oracle, re.M):
        return "kicker"
    colored = re.search(r"(?m)^(White|Blue|Black|Red|Green) (creature )?spells you cast cost \{1\} less to cast", oracle)
    if colored:
        return "reduce:{}:{}:1".format(colored[1], "Creature" if colored[2] else "Instant")
    for phrase, kind in [
        ("Instant and sorcery spells you cast", "Instant"),
        ("Colorless spells you cast", "Colorless"),
        ("Artifact spells you cast", "Artifact"),
        ("Creature spells with flying you cast", "Flying"),
        ("Spells with flash you cast", "Flash"),
        ("Spells you cast", "Instant"),
        ("Dragon spells you cast", "Dragon"),
        ("Hydra spells you cast", "Hydra"),
        ("Dinosaur spells you cast", "Dinosaur"),
        ("Lesson spells you cast", "Lesson"),
        ("Equipment and Vehicle spells you cast", "Equipment"),
        ("Demon, Horror, and Nightmare spells you cast", "Demon"),
        ("Cleric, Rogue, Warrior, and Wizard spells you cast", "Wizard"),
        ("Klingon and Warrior spells you cast", "Warrior"),
    ]:
        match = re.search(rf"^{phrase} cost \{{(\d+)\}} less to cast(?:\.| and )", oracle, re.M)
        if match:
            return f"reduce:Blue:{kind}:{match[1]}"
    if "Noncreature spells cost {1} more to cast." in oracle:
        return "tax"
