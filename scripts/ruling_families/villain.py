"""Multiplayer choices, departures, opponent counts and voting."""
def select(row,card):
    t=row["comment"].lower().replace("’","'").replace("“",'"').replace("”",'"')
    n=row["card"]
    if "villainous choice" in t:
        if t.startswith("a player facing a villainous choice"):
            return "impossible" if n=="The Dalek Emperor" else "shared:impossible"
        if t.startswith(("if a spell or ability requires multiple players to face","when a player faces a villainous choice")):
            if n in ("The Dalek Emperor","Sycorax Commander","Ensnared by the Mara","Missy"):
                return "multiple"
            if n in ("Great Intelligence's Plan","This Is How It Ends") and t.startswith("when"):
                return "single"
            return "shared:multiple"
    if t.startswith("when a player leaves a multiplayer game, any continuous effects") and "detain" in card.get("oracle_text","").lower():
        return "detain"
    if t.startswith("if an effect puts the land onto the battlefield tapped, having two or more opponents"):
        return "land"
    if t.startswith("if you have more than one opponent, this ability can trigger once during each"):
        return "first"
    if t.startswith("in a multiplayer game, once an opponent leaves the game, they won't be considered") and n not in ("Lullmage's Domination","Anticognition"):
        return "grave"
    if "opponents who have left the game aren't counted" in t:
        if n in ("Blazing Sunsteel","Chittering Witch","Silverwing Squadron","Gluttonous Troll","Voice of Many"):
            return "count"
    if t.startswith("in a multiplayer game, if") and "owner leaves the game" in t and "controller leaves the game" in t and "is exiled" in t:
        return "owner"
    if t.startswith("players can lose more life than they have") and "Exsanguinate" in n:
        return "drain"
    if t.startswith("the effects of each council's dilemma ability happen") or t.startswith("unlike the will of the council cards"):
        return "tally"
    if t.startswith('abilities that trigger "whenever players finish voting"'):
        if n in ("Círdan the Shipwright","Mob Verdict","Vault 11: Voter's Dilemma"):
            return "shared:finish"
        return "finish"
    if t.startswith("the ability only affects spells and abilities that use the word") and "vote" in t:
        return "nonvote"
    if n.startswith("Archetype of "):
        for phrase,key in [("the archetype's second ability","both"),("if you and an opponent each control","mirror"),("while you control an archetype","spell"),("conversely, continuous effects generated","resume")]:
            if t.startswith(phrase):
                return "archetype:"+key
    if n in ("Frozen Aether","Kismet","Underworld Dreams","Havoc","Aura of Silence") and "affects all opponents" in t:
        return "all"
    if "effect does nothing if you concede the game" in t:
        return "concede"
