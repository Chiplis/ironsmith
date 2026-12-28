"""Shield counters, protection from destruction, and damage prevention."""
import re


def select(row, card):
    t = row["comment"].translate(str.maketrans("’“”", "'\"\""))
    n = row["card"]
    oracle = card.get("oracle_text", "")
    for intro, mode in (
        ("A creature with a shield counter on it may still be destroyed by state-based", "lethal"),
        ("If a permanent that would be dealt damage has more than one shield counter", "multiple"),
        ("If a permanent with a shield counter is dealt unpreventable damage", "bypass"),
        ("Shield counters don't prevent players from sacrificing", "sacrifice"),
        ("Removing a shield counter in this way isn't the same as regenerating", "destroy"),
        ("Removing a shield counter when a permanent would be dealt damage or destroyed", "destroy"),
        ('"Shield" is not an ability that creatures have and shield counters are not keyword', "blank"),
        ('"Shield" is not an ability that permanents have and shield counters are not keyword', "blank"),
    ):
        if t.startswith(intro):
            if n in {"Boon of Safety", "Protection Magic"}:
                kind = "spell"
            elif n in {"Brokers Veteran", "Brotherhood Outcast", "Family's Favor",
                       "Kros, Defense Contractor", "Perrie, the Pulverizer",
                       "Proud Pack-Rhino", "Singer of Swift Rivers", "Shield Broker"}:
                kind = "trigger"
            elif n == "Diamond City":
                kind = "transfer"
            elif n == "Undercover Operative" or ("enters with" in oracle and "Creature" in card.get("type_line", "")):
                kind = "entry"
            else:
                return "shared:shield:" + mode
            return f"{kind}:{mode}"
    if t.startswith("If a player controls an artifact creature with a shield counter on it as Structural Assault"):
        return "structural"
    if t.startswith("If Call In a Professional deals damage to a creature with a shield counter"):
        return "professional"
    if n.startswith("Phantom "):
        if t.startswith("If this creature has no +1/+1 counters on it"):
            return "phantom:zero"
        if t.startswith("If this creature would be dealt damage from multiple sources at the same time"):
            return "phantom:combat"
        if t.startswith("If damage that would be dealt to this creature can't be prevented"):
            return "phantom:bypass"
    if "infect" in oracle.lower():
        if t.startswith("The -1/-1 counters remain on the creature indefinitely. They're not removed if the creature regenerates"):
            return "infect:cleanup"
        if t.startswith("If damage from a source with infect that would be dealt to a player is prevented"):
            return "infect:prevent"
    if n.startswith(("Circle of Protection:", "Rune of Protection:")) and t.startswith("Can be used even when there is no damage to prevent."):
        return "circle"
    if n in {"Goblin Turncoat", "Nightscape Familiar", "Patchwork Gnomes", "Skithiryx, the Blight Dragon", "Spectral Lynx", "Spiritmonger"}:
        if re.search(r"can regenerate even if it isn't in combat|creates a replacement effect that acts like a shield|You can activate the regeneration ability even if", t):
            return "regenerate"
    if t.startswith('Lethal damage and effects that say "destroy"') and n != "Elspeth, Knight-Errant":
        return "indestructible"
