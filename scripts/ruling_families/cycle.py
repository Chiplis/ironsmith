"""Cycling with no legal targets, hand permissions, discards and cleanup."""

_ALL = {"Creeping Dread","Cunning Lethemancer","Delirium Skeins","Enemy of Enlightenment",
        "Geier Reach Sanitarium","Kardur's Vicious Return","Liliana of the Veil",
        "Liliana, Heretical Healer // Liliana, Defiant Necromancer","Liliana, Waker of the Dead",
        "Miasmic Mummy","Neheb, the Worthy","Rotting Rats","Stronghold Rats"}
_THEM = {"Bad Deal","Cavern Whisperer","Elderfang Disciple","Elvish Doomsayer",
         "Hecteyes","Invasion of Amonkhet // Lazotep Convert","Kaya, Ghost Assassin",
         "Kroxa, Titan of Death's Hunger","Malboro","Nezumi Informant",
         "Nicol Bolas, the Ravager // Nicol Bolas, the Arisen","Refurbished Familiar",
         "Scythe Specter","The Eldest Reborn","Vicious Rumors"}
_LIMITS = {"Cursed Rack":4,"Doctor Octopus, Master Planner":8,"Null Profusion":2,"Recycle":2,
           "Necrodominance":5,"Twenty-Toed Toad":20,"Midnight Oil":3,
           "Tamiyo, Collector of Tales":5,"Inspired Idea":4,"Harness Infinity":7,
           "Praetor's Counsel":0,"Marina Vendrell's Grimoire":0}
_NO_TARGET = {"Choking Tethers","Gempalm Polluter","Jund Sojourners","Resounding Scream",
              "Resounding Thunder","Solar Blast","Sunfire Balm"}
_NO_TRIGGER = {"Crystalline Resonance","Drannith Healer","Drannith Stinger","Escape Protocol",
              "Flourishing Fox","Magmakin Artillerist","Prickly Marmoset","Reptilian Reflection",
              "Savai Thundermane","Snare Tactician","Valiant Rescuer"}


def select(row,card):
    n = row["card"]
    t = row["comment"].lower().replace("’","'")
    oracle = card.get("oracle_text","").lower()
    if "discard" in t and n in _ALL | _THEM:
        if ("in turn order" in t or "without revealing" in t or "set it aside" in t or "simultaneously" in t) and "madness" not in t and "sacrifice" not in t:
            return "all" if n in _ALL else "them"
        if n=="Bad Deal" and t.startswith(("each player loses", "if an opponent has just one")):
            return "short"
        if n in {"Creeping Dread","Enemy of Enlightenment"} and t.startswith(("if a player has no cards in hand", "if any player can't discard")):
            return "skip"
        if n=="Creeping Dread" and t.startswith("if an opponent discards a card that shares two"):
            return "double"
    if n=="Abyssal Nocturnus" and t.startswith("if your opponent discards multiple cards"):return "cleanup"
    if "maximum hand size" in t or "multiple effects modify your hand size" in t:
        if n in _LIMITS:
            return f"limit:{_LIMITS[n]}"
        if n in {"Abyssal Nocturnus","Liliana's Caress","Mystic Redaction","Invasion of Kaldheim // Pyre of the World Tree"}:
            return "cleanup"
    if t.startswith(("you can cycle this card even if","you can cycle a card even if")):
        if n in _NO_TARGET:return "absent"
        if n in _NO_TRIGGER:return "observer"
        if n in {"Rampaging War Mammoth","Resounding Silence","Webstrike Elite"}:return "optional"
        if n in {"Gempalm Strider","Shark Typhoon","Dismantling Wave","Yidaro, Wandering Monster"}:return "untargeted"
    if t.startswith("if a channel ability requires a target") and "channel —" in oracle:
        if n=="Twinshot Sniper":return "channel"
        if n in {"Saiba Trespassers","Shigeki, Jukai Visionary","Mnemonic Sphere","Reinforced Ronin","Born to Drive","Careful Cultivation","Greater Tanuki","Sokenzan, Crucible of Defiance","Sunblade Samurai","Takenuma, Abandoned Mire"}:
            return "channel-control"
    if t.startswith("the triggered ability acts as a cycle-triggered") or (n=="Grixis Sojourners" and "may target grixis" in t):
        return "sojourn"
    if t.startswith(("mountaincycling is","plainscycling is","slivercycling is","wizardcycling is","swampcycling is","forestcycling is","any ability that triggers whenever a card is cycled","unlike a normal cycling ability, slivercycling")):
        return "typed"
    if n=="Stabilizer" and "landcycling" in t:return "block"
    if n=="Vile Manifestation" and ("cycling" in t or "power is 0" in t):return "power"
    if n=="New Perspectives" and ("cycling" in t or "wish to cycle" in t):return "free"
    if n=="Sacred Excavation" and "cycling" in t:return "recover"
    if n=="Abandoned Sarcophagus" and t.startswith(("certain older cards", "abandoned sarcophagus doesn't grant")):return "permit"
    if "cycl" in t and "land cards in your graveyard" in t and n in {"Ramunap Excavator","Crucible of Worlds","Hazezon, Shaper of Sand","Ancient Greenwarden","Perennial Behemoth","Icetill Explorer","Szarel, Genesis Shepherd"}:
        return "land"
    if "cycling" in t and n in {"Agatha of the Vile Cauldron","Biomancer's Familiar","Training Grounds","Blossoming Tortoise","Forensic Gadgeteer"}:
        return "price"
    if "cycling" in t and n in {"Collector Ouphe","Cursed Totem","Grand Abolisher","Stony Silence","Experimental Frenzy"}:
        return "zone"
    if n in {"Drownyard Lurker","Warped Tusker","Astral Drift"} and "cycling ability" in t and "resolve" in t:
        return "early"
    if n=="Bone Miser" and ("discard" in t or "mana ability" in t):return "miser"
