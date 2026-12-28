"""Library-top visibility, kinship and the order of scry, surveil and explore."""


def select(row, card):
    t = row["comment"].translate(str.maketrans("’“”", "'\"\""))
    name = row["card"]
    if t.startswith("If no card is revealed, most likely because that player's library is empty"):
        if name in {
            "Brazen Buccaneers", "Cenote Scout", "Dire Fleet Interloper", "Emissary of Sunrise",
            "Ixalli's Diviner", "Jadelight Ranger", "Kinjalli's Dawnrunner", "Merfolk Branchwalker",
            "Pathfinding Axejaw", "Queen's Agent", "River Herald Guide", "River Herald Scout",
            "Seekers' Squire", "Siren Lookout", "Sunrise Seeker", "Tishana's Wayfinder",
        }:
            return "explore_twice" if name == "Jadelight Ranger" else "explore"
        return "shared:empty"
    if t.startswith("If you reveal a nonland card the first time Jadelight Ranger explores"):
        return "explore_twice"
    if t.startswith("If you have multiple creatures with kinship abilities"):
        return "kinship_pair"
    if t.startswith("After the kinship ability finishes resolving"):
        return "kinship_top"
    if t.startswith("You don't have to reveal the top card of your library, even if it shares a creature type"):
        return "kinship_may"
    if "you still have the option to reveal it or not as part of a kinship ability" in t:
        return "kinship_public"
    if name not in {"Gwenom, Remorseless", "The Belligerent", "Glowcap Lantern", "Ranger Class"}:
        if t.startswith("If the top card of your library changes") and "until" in t:
            return "announce_public" if "revealed until" in t or "don't reveal" in t else "announce_private"
        if ("look at the top card of your library whenever you want" in t
                and "priority" in t and "stack" in t):
            return "private"
        if t.startswith("The top card of your library isn't in your hand") and "discard" in t:
            return "not_hand"
    if name in {"Dimir Spybug", "Thoughtbound Phantasm", "Blood Operative",
                "Disinformation Campaign", "Mirko, Obsessive Theorist", "Whispering Snitch"}:
        if t.startswith(('An ability that triggers "whenever you surveil"',
                         "You put only one +1/+1 counter on")):
            return "watch"
        if t.startswith("If you surveil and put Blood Operative into your graveyard"):
            return "watch_milled"
    if t.startswith("You do the three different scry actions in sequence"):
        return "three_scries"
    if t.startswith("You perform the actions stated on a card in sequence."):
        if name.startswith("Temple of ") or name in {
            "Barrier of Bones", "Dimir Informant", "Horizon Scholar", "Lazav, the Multifarious",
            "Omenspeaker", "Watcher in the Mist", "Whisper Agent",
        }:
            return "entry_surveil" if "surveil" in t else "entry_scry"
        if name in {"Battlewise Valor", "Titan's Strength", "Dazzling Lights",
                    "Lost in a Labyrinth", "Magma Jet", "Spark Jolt", "Bolt of Keranos",
                    "Rage of Purphoros", "Fated Conflagration", "Fated Infatuation",
                    "Artisan's Sorrow", "Deadly Visit", "Price of Fame", "Vanquish the Foul",
                    "Portent of Betrayal", "Unexplained Disappearance", "Voyage's End",
                    "Sudden Storm", "Mephitic Vapors", "Scouring Sands", "Fated Intervention"}:
            return "sequence"
        if name == "Discovery // Dispersal":
            return "then_draw"
    if name in {"Consuming Ashes", "Perilous Voyage"} and t.startswith("Use the") and "mana value" in t:
        return "last_known"
    if name in {"Sudden Storm", "Glimpse the Sun God"} and t.startswith("If you choose zero targets"):
        return "zero"
    if name in {"Deadly Visit", "Price of Fame", "Artisan's Sorrow"} and "indestructible" in t:
        return "indestructible"
    if name in {"Lost in Space", "Banishing Betrayal", "Shattered Wings",
                "He's Dead, Jim", "Unsubtle Mockery", "Consuming Ashes", "Gods Willing",
                "Daring Escape", "Boon of Safety", "Portent of Betrayal", "Perilous Voyage"}:
        if "illegal target" in t or "target is illegal" in t or "target is not legal" in t:
            return "illegal"
    return None
