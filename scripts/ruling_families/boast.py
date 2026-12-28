"""Post-declaration ability windows, attack triggers and late power changes."""
import re


def select(row, card):
    face = (card.get("card_faces") or [card])[0]
    name = face["name"]
    typ = face.get("type_line", "")
    txt = face.get("oracle_text", "").lower()
    r = row["comment"].lower().replace("’", "'").replace("“", '"').replace("”", '"')
    if "boast —" in txt:
        cost = "".join(re.findall(r"\{([0-9wubrg])\}", txt.split("boast —")[1].split(":")[0]))
        for prefix, mode in (
            ("a boast ability can be activated at any point", "steps"),
            ("if a creature with a boast ability is put", "entry"),
            ("if it's not your turn and you gain control of a creature with a boast", "control"),
        ):
            if r.startswith(prefix):
                return f"boast:{mode}:{cost}"
    if "ninjutsu" in r and name in {
        "Kaito, Bane of Nightmares", "Ninja of the Deep Hours", "Yuffie, Materia Hunter",
        "Yuriko, the Tiger's Shadow", "Satoru Umezawa"
    }:
        if "commander tax" in r or "triggered ability triggers" in r:
            return None
        if "first strike" in r:
            return "ninja:strike"
        if "same player" in r or "although" in r:
            return "ninja:target"
        if "only after blockers" in r or "during the declare blockers" in r:
            return "ninja:steps"
        if "you reveal" in r:
            return "ninja:reveal"
        if "removing satoru" in r:
            return "ninja:remove"
    m = re.search(r"(?:^|, |and )annihilator (\d+)\b", txt, re.M)
    if m and name != "Azlask, the Swelling Scourge" and ("Creature" in typ or name in {"Eldrazi Conscription", "Nazgûl Battle-Mace"}):
        if r.startswith("if a creature with annihilator is attacking a planeswalker"):
            return "annihilator:walker:" + m.group(1)
        if r.startswith("annihilator abilities trigger and resolve"):
            return "annihilator:sac:" + m.group(1)
    if re.search(r"^enlist\b", txt, re.M):
        for prefix, mode in (
            ("to enlist a creature", "eligible"),
            ("when a player taps a creature for an attacking creature's enlist", "bonus"),
            ("the attacking player chooses whether to tap a creature for an enlist", "timing"),
            ("you may tap only one creature for an enlist", "once"),
        ):
            if r.startswith(prefix):
                return "enlist:" + mode
    if "Creature" in typ and re.search(r"^melee\b", txt, re.M):
        if r.startswith("creatures that enter the battlefield attacking were never declared"):
            return "melee:entry"
        if r.startswith("you determine the size of the bonus as the melee ability"):
            return "melee:gone"
        if r.startswith("melee will trigger if the creature"):
            return "melee:walker"
    if "Creature" in typ and re.search(r"^mentor\b", txt, re.M) and r.startswith("if the target creature's power is no longer less than the attacking creature's power"):
        return "mentor"
    if name not in {"Ghirapur Guide","Rhonas's Stalwart"} and "Creature" in typ and "can't be blocked by creatures with power 2 or less" in txt and r.startswith("once a creature with power 3 or greater has blocked"):
        return "evasion:three"
    if "skulk" in txt and ("Creature" in typ or name in {"Skeleton Key","Behind the Scenes"}):
        if r.startswith("skulk matters only"):
            return "evasion:late"
        if r.startswith("if you cause a creature to have 0 power or less"):
            return "evasion:zero"
    if "decayed" in txt:
        for prefix, mode in (
            ("decayed does not grant haste", "sick"),
            ("decayed does not create any attacking", "optional"),
            ("once a creature with decayed attacks", "loss"),
            ("decayed represents a static ability", "block"),
        ):
            if r.startswith(prefix):
                actual = name in {"Ghoulcaller's Harvest", "No Way Out", "Revenge of the Drowned",
                                  "Rotten Reunion", "Startle", "Flip the Switch", "Jadar, Ghoulcaller of Nephalia",
                                  "Hobbling Zombie", "Ghoulish Procession", "Diregraf Horde", "Falcon Abomination"}
                return ("" if actual else "shared:") + "decayed:" + mode
