"""CR 608.2b. Generic rulings use a named, targeted representative.
Card-specific rulings must use the original subject's resolution program.
"""

_SHARED = {
    "Some spells and abilities that investigate may require targets.": ("clue", "Auspicious Arrival"),
    "Some spells and abilities that cause the Ring to tempt you may require targets.": ("ring", "Claim the Precious"),
    "Some spells and abilities that create Food tokens may require targets.": ("food", "Bake into a Pie"),
    "Some spells and abilities that create Role tokens require targets.": ("role", "Monstrous Rage"),
    "Some spells and abilities that empower Jace may require targets.": ("jace", "No Admittance"),
    "Some spells and abilities that create Mutagen tokens require targets.": ("mutagen", "Return to the Sewers"),
    "Some spells and abilities that create Junk tokens may require targets.": ("junk", "Break Down"),
    "Some spells that instruct you to create a Blood token require targets.": ("blood", "Grisly Ritual"),
    "Some spells and abilities that cause you to discover may require targets.": ("discover", "Daring Discovery"),
    "Some spells and abilities that cause you to proliferate may require targets.": ("proliferate", "Atomize"),
    "If the targeted land becomes an illegal target before the spell or ability that includes earthbend resolves": ("earthbend", "Earthbending Lesson"),
    "Scry appears on some spells and abilities with one or more targets.": ("scry", "Magma Jet"),
    "Some spells that instruct you to surveil require targets.": ("surveil", "Deadly Visit"),
    "If all of the spell's targets are illegal when the spell tries to resolve, it won't resolve and none of its effects will happen.": ("multiple", "Cone of Flame"),
}

# These instances can test the subject directly on the same board.
_DIRECT = {
    "clue": {"Out Cold"},
    "food": {"Shelob's Ambush", "Fell the Pheasant"},
    "ring": {"Bombadil's Song", "Dreadful as the Storm", "Ranger's Firebrand", "Slip On the Ring"},
    "mutagen": {"Mutant Chain Reaction"},
    "jace": {"Tam's Resistance"},
    "blood": {"Bloody Betrayal"},
    "scry": {"Portent of Betrayal", "Rage of Purphoros", "Vanquish the Foul", "Sudden Storm"},
}

# Each card uses one target and an unconditional rider in the fixture.
_NAMED = {
    "draw": {
        "Annihilate", "Argent Mutation", "Code of Constraint", "Enter the Enigma",
        "Fists of Flame", "Fleeting Distraction", "Guided Strike", "Honor",
        "Impolite Entrance", "Irresistible Prey", "Leave in the Dust",
        "Might of the Meek", "Renegade Tactics", "Rile", "Topple the Statue",
        "Verdant Rebirth", "Wildsize", "True Love's Kiss", "Slice in Twain",
        "Repulse", "Galestrike", "Gust of Wind", "Hithlain Knots", "Twitch",
        "Temporal Machinations", "Charge Through", "Escape Detection", "Killian's Confidence",
        "Eject", "Glacial Grasp", "Chilling Trap", "Oblivion's Hunger", "Deadly Embrace",
    },
    "land_draw": {"Cleansing Wildfire", "Geomancer's Gambit"},
    "life1": {"Nightmare's Thirst"},
    "life2": {"Battlefield Promotion", "Moment of Craving", "Moment of Triumph",
              "Sorin's Thirst", "Sephiroth's Intervention", "Vraska's Contempt",
              "Winter's Intervention", "Deadly Riposte", "Eriette's Lullaby", "Aerial Predation", "Cursebreak"},
    "life3": {"Smiting Helix", "Triumphant Surge", "Lich's Caress", "Lightning Helix"},
    "life-3": {"Anguished Unmaking"},
    "drain2": {"Hideous End", "Certain Death"},
    "drain3": {"Inevitable Defeat"},
    "life4": {"Invoke the Divine", "Springsage Ritual", "Covenant of Blood", "Feast of Blood"},
    "token": {"Angelic Ascension", "Banish into Fable", "Beast Within", "Bovine Intervention",
              "Crib Swap", "Fungal Infection", "Pongify", "Rapid Hybridization", "Ravenform",
              "Renegade's Getaway", "Savor", "Secure the Scene", "Stroke of Midnight"},
    "land_token": {"Survey the Wreckage"},
    "grave_token": {"Beckon Apparition", "Emergency Weld", "Mourner's Surprise", "Vile Rebirth"},
    "scry": {"Chain to Memory", "Cruel Finality", "Expose to Daylight", "Fateful End",
             "Get the Point", "Inordinate Rage", "Jaya's Greeting", "Samut's Sprint",
             "Select for Inspection", "Skywhaler's Shot", "Storm Strike"},
    "land_scry": {"Rubble Reading"},
}


def select(row, card):
    text = row["comment"].replace("’", "'")
    if "illegal" not in text or "target" not in text:
        return None
    if card.get("layout") == "prepare" or "{E}" in text or "energy" in text.lower():
        return None
    for prefix, (scenario, representative) in _SHARED.items():
        if text.startswith(prefix):
            if scenario in ("scry", "surveil"):
                from . import library
                if library.select(row, card):
                    return None
            if row["card"] == representative or row["card"] in _DIRECT.get(scenario, ()):
                return scenario
            return "shared:" + scenario
    if row["card"] == "Daring Discovery" and text.startswith("You can cast Daring Discovery with no targets"):
        return "discover"
    if not any(key in text for key in ("illegal target", "target is illegal", "target becomes illegal")):
        return None
    if "ability" in text or "targets" in text:
        return None
    for scenario, names in _NAMED.items():
        if row["card"] in names:
            return scenario
    return None
