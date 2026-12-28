"""Saddle, crew, animation, untap costs and evasion rulings."""
import re


def mana(text):
    # One legal payment for each printed hybrid symbol.
    return "".join(re.findall(r"\{([wubrg0-9])(?:/[wubrg])?\}", text))


def select(row, card):
    r = row["comment"].lower().replace("’", "'").replace("“", '"').replace("”", '"')
    face = (card.get("card_faces") or [card])[0]
    name = face["name"]
    typ = face.get("type_line", "")
    txt = face.get("oracle_text", "").lower()
    mount = re.search(r"^saddle (\d+)", txt, re.M)
    if mount:
        n = mount.group(1)
        if r.startswith('"saddle n" means'):
            return "saddle:cost:" + n
        if r.startswith('"saddled" isn'):
            return "saddle:status:" + n
        if r.startswith("you may activate a permanent's saddle"):
            return "saddle:repeat:" + n
        if 'triggers when a creature "attacks while saddled"' in r and "attacks while saddled" in txt:
            return "saddle:attack:" + n
    if name == "Adrestia" and "crewed" in r and "assassin" in r:
        return "assassin"
    if "can't crew vehicles" in r and "crew vehicles" in txt:
        return "crew_aura"
    if "Creature" in typ:
        if "horsemanship" in txt and r.startswith("despite the similarities between horsemanship"):
            return "horse"
        if re.search(r"(^|, )reach\b", txt, re.M) and r.startswith("this card now uses the reach keyword"):
            return "reach"
        if r.startswith("multiple instances of menace on the same creature"):
            # Static, activated or counter-triggered sources of menace.
            costs = {"Hagra Constrictor": "-", "Two-Headed Sliver": "-", "Immolation Shaman": "3rr",
                     "Kozilek's Shrieker": "1", "Weldfast Monitor": "r", "Dreamdrinker Vampire": "1b"}
            if name in costs:
                return "menace:" + costs[name]
        if "unleash" in txt:
            if r.startswith("a creature with unleash can't block"):
                return "unleash:late"
            if r.startswith("putting a +1/+1 counter on a creature with unleash"):
                return "unleash:block"
            if r.startswith("the unleash ability applies"):
                return "unleash:zones"
            if r.startswith("you make the choice to have the creature with unleash"):
                return "unleash:stack"
        if "{q}" in txt and name != "Crackleburr":
            cost = mana(txt.split("{q}")[0].split("\n")[-1])
            if "{q}" in r and "already untapped" in r:
                return "untap:ready:" + cost
            if "{q}" in r and "since your most recent turn began" in r:
                return "untap:sick:" + cost
            if r.startswith("when you activate an {q} ability"):
                return "untap:pay:" + cost
    if "Land" in typ or name == "Fountain of Ichor":
        m = re.search(r"^((?:\{[0-9wubrg]\})+): [^\n]*becomes? (?:an? )?\d+/\d+ [^\n]*creature", txt, re.M)
        if m and "haste" not in txt and name != "Crawling Barrens":
            if r.startswith("when a land becomes a creature, that doesn't count"):
                return "land:entry:" + mana(m.group(1))
            if "control" in r and "mana ability or attack" in r:
                return "land:sick:" + mana(m.group(1))
