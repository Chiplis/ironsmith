"""Combat declarations, battle defense, banding, evasion and resolved goad."""
import re


def select(row, card):
    r = row["comment"].replace("’", "'").lower()
    front = (card.get("card_faces") or [card])[0]
    typ = front.get("type_line", "")
    oracle = front.get("oracle_text", "").lower()
    if "Battle — Siege" in typ:
        for start, key in (
            ("a siege's controller can't be its protector", "siege_control"),
            ("as a siege enters the battlefield, its controller chooses", "siege_choice"),
            ("a battle can be attacked by all players", "siege_attack"),
            ("only creatures controlled by a battle's protector", "siege_block"),
            ("a battle can be dealt damage and be target", "siege_target"),
            ("damage dealt to a battle causes", "siege_damage"),
            ("a battle's “defense” is displayed", "siege_defense"),
            ('a battle\'s "defense" is displayed', "siege_defense"),
            ("if a battle has no defense counters", "siege_zero"),
            ("if a siege never had defense counters", "siege_never"),
            ("in a multiplayer game, if the protector of a battle leaves", "siege_leave"),
            ("if a battle that's being attacked somehow stops being a battle", "siege_change"),
            ("battles can't attack or block", "siege_animate"),
        ):
            if r.startswith(start):
                return key
    if "goad" in oracle:
        for start, key in (
            ("being goaded isn't an ability", "goad_loss"),
            ("attacking with a goaded creature doesn't cause", "goad_again"),
            ("if a creature you control has been goaded by multiple", "goad_multiple"),
            ("if the creature doesn't meet any of the above exceptions and can attack, it must attack a player other", "goad_other"),
            ("if, during a player's declare attackers step, a creature that player controls that's been goaded is tapped", "goad_tapped"),
        ):
            if r.startswith(start):
                return key
    if "Creature" not in typ:
        return None
    if re.search(r"(?:^|[;,] )banding\b", oracle, re.M):
        if r.startswith("a maximum of one nonbanding"):
            return "band_limit"
        if r.startswith("creatures in the same band"):
            return "band_same"
        if r.startswith("if a creature with banding attacks,"):
            return "band_block"
        if r.startswith("if a creature in combat has banding,"):
            return "band_damage"
    if "shadow" in oracle:
        if r.startswith("if an attacking creature has multiple evasion"):
            return "shadow_flying"
        if r.startswith("multiple instances of shadow"):
            return "shadow_twice"
        if r.startswith("once a creature has been blocked, that creature remains blocked") and "shadow" in r:
            return "shadow_late"
    if "saddle" in oracle and r.startswith("creatures with saddle can attack or block"):
        return "saddle"
    if "dash" in oracle and r.startswith("you don't have to attack with the creature with dash"):
        return "dash_forced" if "attacks each combat if able" in oracle else "dash"
    return None
