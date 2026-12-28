"""Animation, crew and station. Encode printed numbers independently of runtime data."""
import re

CREW = {
    "any untapped creature you control can be tapped to pay a crew": "fresh",
    "creatures that crew a vehicle aren't attached": "separate",
    "each vehicle is printed with a power": "printed",
    "for a vehicle to be able to attack": "combat",
    "if a permanent becomes a copy of a vehicle": "copy",
    "if an effect causes a vehicle to become an artifact creature with a specified": "override",
    "once a vehicle becomes a creature, it behaves": "sick",
    "when a vehicle becomes a creature, that doesn't count": "entry",
    "you may activate a crew ability of a vehicle even if": "again",
    "you may tap more creatures than necessary to activate a crew": "extra",
    "once a player announces that they are activating a crew": "cost",
}
STATION = {
    "even if a permanent with station has equal": "above",
    "if the tapped creature has negative power": "negative",
    "use the tapped creature's power as the station": "power",
    "a station card is a card with the station": "timing",
    "if a permanent with station becomes a creature": "attack",
    "if a station card has a power": "zone",
    "if an effect causes a permanent with station to become a creature": "override",
    "if that station symbol is in the same striation": "threshold",
    "the abilities of a permanent with station are based": "change",
    "if another permanent becomes a copy of a permanent represented by a station": "copy",
}
GEAR = {
    "an equipment creature can never become attached to itself": "self",
    "an equipment creature with reconfigure can be attached": "external",
    "as soon as an equipment creature with reconfigure stops": "shed",
    "attaching an equipment with reconfigure to a creature causes": "types",
    "similarly, if an equipment is tapped, its reconfigure": "tapped",
    "an equipment doesn't become tapped when the permanent": "independent",
    "reconfigure represents two activated abilities": "timing",
}


def select(row, card):
    r = row["comment"].lower().replace("’", "'")
    face = (card.get("card_faces") or [card])[0]
    typ = face.get("type_line", "")
    oracle = face.get("oracle_text", "").lower()
    p, t = str(face.get("power")), str(face.get("toughness"))
    if "Vehicle" in typ and "crew " in oracle and p.isdigit() and t.isdigit():
        for start, case in CREW.items():
            if r.startswith(start):
                return f"crew:{case}:{p}:{t}"
    if "station" in oracle:
        levels = re.findall(r"^(\d+)\+\s*\|", oracle, re.M)
        # Some ships gain further abilities after becoming creatures.
        threshold = re.search(r"an artifact creature at (\d+)\+", oracle)
        for start, case in STATION.items():
            if levels and r.startswith(start):
                if case in ("above", "timing", "negative", "power"):
                    return f"station:{case}:{levels[-1]}"
                if p.isdigit() and t.isdigit():
                    # At its final threshold, Class-4 Tactical Cube's anthem
                    # also applies to the Cube itself. The test reads final P/T.
                    anthem = re.search(
                        r"^artifact creatures you control get \+(\d+)/\+(\d+)\.$",
                        oracle, re.M,
                    )
                    dp, dt = map(int, anthem.groups()) if anthem else (0, 0)
                    level = threshold[1] if threshold else levels[-1]
                    return f"station:{case}:{level}:{int(p)+dp}:{int(t)+dt}"
    if "Equipment" in typ and "reconfigure" in oracle:
        for start, case in GEAR.items():
            if r.startswith(start):
                return f"gear:{case}"
    if r.startswith(("a noncreature permanent that turns into a creature", "a land that becomes a creature may be affected")):
        # Probe the shared animation rule on the actual noncreature permanent.
        if any(t in typ for t in ("Land", "Artifact", "Enchantment")) and not any(t in typ for t in ("Creature", "Aura")) and "haste" not in oracle:
            return "animate"
    return None
