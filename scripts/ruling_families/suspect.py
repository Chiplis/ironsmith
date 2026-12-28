"""Suspect, phasing and attachment control at resolution."""
SUSPECT = {
    "Barbed Servitor": "self", "Frantic Scapegoat": "self", "Person of Interest": "self",
    "Repeat Offender": "act", "Rubblebelt Braggart": "self",
    "Convenient Target": "aura", "Incriminating Impetus": "aura",
    "Agrus Kos, Spirit of Justice": "trigger", "Clandestine Meddler": "trigger",
    "Hot Pursuit": "trigger", "J. Jonah Jameson": "trigger",
    "Nelly Borca, Impulsive Accuser": "trigger", "Rune-Brand Juggler": "trigger",
    "Case of the Stashed Skeleton": "token", "It Doesn't Add Up": "return",
    "Absolving Lammasu": "clear", "Airtight Alibi": "clear_aura",
}
PHASE = {
    "Blink Dog": "self", "Robe of Stars": "equip", "The Moment": "act",
    "The Pandorica": "act", "Teferi, Master of Time": "teferi",
    "Teferi, Timeless Voyager": "voyager",
    "Talon Gates of Madara": "trigger", "Guardian of Faith": "trigger",
    "Oubliette": "trigger", "Out of Time": "mass",
    "U.S.S. Defiant, Mirror Migrant": "trigger", "Ferris Wheel": "trigger",
    "Clever Concealment": "spell", "Divine Smite": "spell",
    "Galadriel's Dismissal": "spell", "March of Swirling Mist": "spell",
    "Slip Out the Back": "spell", "Teferi's Protection": "all",
    "Teferi's Reproach": "opponent",
}
CONTROL = {
    "Captivating Vampire": "act", "Agent of Treachery": "trigger",
    "Akroan Conscriptor": "trigger", "Coercive Recruiter": "trigger",
    "Jeering Instigator": "trigger", "Firbolg Flutist": "trigger",
    "Switcheroo": "exchange", "Role Reversal": "exchange",
    "Wrong Turn": "wrong", "Rowan, Fearless Sparkmage": "rowan",
    "Oko, Thief of Crowns": "oko", "Kitsune, Dragon's Daughter": "trade",
    "The Trickster-God's Heist": "trade",
}


def select(row, card):
    r = row["comment"].lower().replace("’", "'").replace("“", '"').replace("”", '"')
    n = row["card"]
    front = (card.get("card_faces") or [card])[0]
    text = front.get("oracle_text", "")
    if r.startswith(("gaining control of a creature doesn't cause you", "gaining control of a permanent doesn't cause you")) and "control of any auras or equipment attached to it" in r:
        if n in CONTROL:
            return "control:" + CONTROL[n]
        if "Aura" in front["type_line"] and "You control enchanted" in text:
            return "control:aura"
        if "Gain control of target creature" in text or n in {"Besmirch", "Harness by Force", "Mass Mutiny"}:
            if "Instant" in front["type_line"] or "Sorcery" in front["type_line"]:
                return "control:spell"
        return "shared:control:generic"
    for prefix, key in (
        ("when an effect suspects a creature, it becomes suspected.", "status"),
        ("if a creature is already suspected, suspecting it again", "repeat"),
        ("if a suspected creature loses all abilities", "strip"),
        ("there's no limit to the number of creatures that can be suspected", "many"),
    ):
        if r.startswith(prefix):
            route = SUSPECT.get(n)
            return ("suspect:" + route if route else "shared:suspect:generic") + ":" + key
    for prefix, key in (
        ("choices made for permanents as they entered the battlefield are remembered", "choice"),
        ("an attacking or blocking creature that phases out", "combat"),
        ("an attacking creature that phases out", "combat"),
        ("phasing out doesn't cause any", "events"),
        ("permanents phase back in during their controller's untap step", "untap"),
        ("permanents that phase out with counters phase in", "counters"),
        ("each aura and equipment attached to a permanent that's phasing out", "attached"),
        ("each aura and equipment that phases out attached to a permanent", "attached"),
        ("while a permanent is phased out, it's treated", "absent"),
        ("phased out permanents are treated", "absent"),
        ("phased-out permanents are treated", "absent"),
        ("a phased-out token will phase in", "token"),
        ("if a token is phased out, it will phase in", "token"),
        ("a creature phased out by", "linked"),
    ):
        if r.startswith(prefix):
            if key == "linked" and n not in ("Oubliette", "The Moment", "Out of Time"):
                return None
            break
    else:
        if "auras and equipment attached to it" in r and "also phase out at the same time" in r:
            key = "attached"
        else:
            return None
    route = PHASE.get(n)
    return ("phase:" + route if route else "shared:phase:generic") + ":" + key
