"""Investigation, collecting evidence, sacrifice and craft materials."""


def select(row, card):
    text = row["comment"].replace("’", "'")
    name = row["card"].split(" // ")[0]
    if text.startswith("If the materials required include multiple objects"):
        if name in {"Altar of the Wretched", "Eye of Ojer Taq", "Paleontologist's Pick-Axe",
                    "Saheeli's Lattice", "Sunbird Standard", "Tetzin, Gnome Champion",
                    "The Enigma Jewel", "Throne of the Grim Captain", "Visage of Dread"}:
            return "materials"
        return "shared:materials"
    if text.startswith("Once you've announced") and "stop you from collecting evidence" in text:
        if name in {"Analyze the Pollen", "Behind the Mask", "Bite Down on Crime", "Crimestopper Sprite",
                    "Vitu-Ghazi Inspector", "Deadly Cover-Up", "Extract a Confession"}:
            return "announce"
        return "shared:announce"
    if text.startswith("You can't cast a spell without choosing legal targets") and "investigate" in text:
        return "targets"
    if text.startswith("The token is named Clue Token"):
        return "shared:clue" if name == "Scuttletide" else "clue"
    if text.startswith("Some abilities trigger") and "sacrifice a Clue" in text:
        return "shared:sacrifice"
    if text.startswith("You can't sacrifice an artifact to generate mana"):
        return "spent"
    rules = {
        "Throne of the Grim Captain": [("The Dinosaur, Merfolk", "distinct")],
        "Market Gnome": [("Market Gnome's last ability", "gnome")],
        "Piper Wright, Publick Reporter": [("If an effect refers", "sacrifice"), ("Piper Wright's last", "sacrifice")],
        "Ulvenwald Mysteries": [("The last ability is a triggered", "ordering"), ("If you sacrifice a Clue", "ordering")],
        "Fleeting Memories": [("If you sacrifice a Clue", "ordering")],
        "Eloise, Nephalia Sleuth": [("Eloise's last ability", "token"), ("If you sacrifice a Clue", "ordering")],
        "Evidence Examiner": [("Evidence Examiner's last ability triggers whenever", "observed")],
        "Surveillance Monitor": [("Surveillance Monitor's last ability triggers whenever", "observed")],
        "Lamplight Phoenix": [("You can't exile Lamplight Phoenix", "phoenix")],
        "Incinerator of the Guilty": [("You may collect evidence 0", "zero")],
        "Syndicate Heavy": [("You investigate just once", "end")],
        "Expose Evil": [("If Expose Evil has at least one target", "optional"), ("You can cast Expose Evil with no targets", "optional")],
        "Out Cold": [("You don't have to choose any targets", "optional")],
        "Lazav, Wearer of Faces": [("If the target of Lazav", "targets")],
        "Parcel Myr": [("Even though it is a Clue", "nontoken"), ("You can't sacrifice Parcel Myr", "spent_myr")],
        "Anchor to Reality": [("You must sacrifice exactly one", "payment")],
        "Artillerize": [("The artifact or creature is sacrificed", "payment")],
        "Analyze the Pollen": [("The collect evidence ability", "nonbasic")],
        "Chatterfang, Squirrel General": [("Chatterfang's second ability applies to all kinds", "squirrels")],
    }
    return next((k for start, k in rules.get(name, ()) if text.startswith(start)), None)
