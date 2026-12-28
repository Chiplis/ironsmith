"""Read numeric thresholds from Oracle data independently of the runtime program."""
import re


def select(row, card):
    r = row["comment"].replace("’", "'").lower()
    text = card.get("oracle_text", "")
    if "level" in r:
        mode = None
        if r.startswith(("a creature's level is based on how many level counters",
                         "level abilities count the number of level counters")):
            mode = "count"
        elif r.startswith("effects that modify a leveler's power"):
            mode = "boost"
        elif r.startswith(("effects that set a leveler's power", "if an effect has set hexdrinker's power")):
            mode = "set"
        elif r.startswith("the abilities a leveler grants to itself"):
            mode = "keep"
        if mode and card["name"] == "Venerated Teacher":
            return f"teacher:{mode}:1:1:2:3:3:7:4:4"
        if mode and "Level up " in text:
            levels = re.findall(r"^LEVEL (\d+)(?:-\d+|\+)\n(\d+)/(\d+)", text, re.M)
            if len(levels) == 2:
                return ":".join(("level", mode, card["power"], card["toughness"],
                                 *levels[0], *levels[1]))
        if card["name"] == "Time of Heroes" and "level counter" in r:
            return "anthem"
    if r.startswith(("each station symbol represents an ability.",
                     "the abilities of a permanent with station are based on the number")):
        rows = re.findall(r"^(\d+)\+ \| (.*)", text, re.M)
        steps = []
        for number, ability in rows:
            if ability.startswith("Flying"):
                key = "fly"
            elif ability.startswith("Artifact creatures you control have flying"):
                key = "fleet"
            elif ability.startswith("Creatures you control get +3/+3"):
                key = "boost"
            elif ability.startswith(("At the beginning", "Multivector Assault Mode")):
                key = "trigger"
            elif ability.startswith("{") and ":" in ability:
                key = "active"
            else:
                return None
            steps.append(number + ":" + key)
        if steps:
            return "station:" + ":".join(steps)
    if r == "while it's a creature, the vehicle has its printed power and toughness.":
        faces = card.get("card_faces", [])
        if len(faces) == 2 and "Living metal" in faces[1].get("oracle_text", ""):
            return f"living:{faces[1]['power']}:{faces[1]['toughness']}"
    if "switch" in r and "power and toughness" in r:
        case = None
        if r.startswith("switching a creature's power and toughness twice"):
            case = "twice"
        if r.startswith("effects that switch a creature's power and toughness"):
            case = "last"
        if r.startswith("because damage remains marked") and "if you switch" in r:
            case = "lethal"
        if case:
            if text.startswith("Switch target creature's power and toughness"):
                return "switch:" + case + ":spell"
            lines = [l for l in text.splitlines() if ": " in l]
            for i, line in enumerate(lines):
                if "Creature" in card.get("type_line", "") and re.search(r": Switch (?:this creature|target creature|each creature)'s power and toughness", line):
                    target = "self" if "this creature's" in line else "target" if "target creature" in line else "all"
                    return f"switch:{case}:{target}:{i}"
    if "Instant" in card.get("type_line", "") and "Choose " not in text:
        stats = re.search(r"target (?:artifact or )?creature[^.\n]*base power and toughness (\d+)/(\d+)", text, re.I)
        if stats and "up to two target" not in text.lower():
            if "overwrite" in r and "power" in r and "toughness" in r:
                case = "set"
            elif r.startswith(("effects that modify", "any effects that modify")) and "power" in r:
                case = "boost"
            elif r.startswith("if the affected creature gains an ability after") and "loses all abilities" in text:
                case = "gain"
            else:
                return None
            return f"spell:{case}:{stats[1]}:{stats[2]}"
    return None
