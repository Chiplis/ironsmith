"""Target announcements, fused resolution order and remaining madness routes."""
import re


def select(row, card):
    t = row["comment"].lower().replace("’", "'")
    name = row["card"]
    text = card.get("oracle_text", "")
    faces = card.get("card_faces", ())
    if len(faces) == 2 and card["layout"] == "split" and "Fuse" in faces[0].get("oracle_text", ""):
        if t.startswith("some split cards with fuse"):
            # These two rulings are routinely printed on the opposite kind of split card.
            return "shared:multi" if "both multicolored" in t else "shared:mono"
        if t.startswith("when resolving a fused split spell with multiple targets"):
            return "partial" if name == "Wear // Tear" else "shared:partial"
        if t.startswith("you can choose the same object as the target of each half"):
            return "same" if name in {"Give // Take", "Armed // Dangerous", "Turn // Burn", "Protect // Serve"} else "shared:same"
        if t.startswith("when a fused split spell resolves") or t.startswith("if you cast ") and "as a fused" in t:
            cases = {"Alive // Well": "alive", "Give // Take": "give", "Toil // Trouble": "toil",
                     "Flesh // Blood": "flesh", "Beck // Call": "beck", "Turn // Burn": "turn",
                     "Catch // Release": "catch", "Breaking // Entering": "break"}
            if name in cases:
                return cases[name]
            if t.startswith("when a fused"):
                return "shared:give"
        if name == "Alive // Well" and t.startswith("count the number of creatures"):
            return "alive"
        if name == "Breaking // Entering" and t.startswith("entering doesn't target"):
            return "break"

    if "Strive" in text:
        price = re.search(r"costs ((?:\{[0-9WUBRG]+\})+) more to cast for each target", text)
        if price:
            if t.startswith("you choose how many targets each spell with a strive"):
                return "strive:" + price[1]
            if t.startswith("if a spell or ability allows you to cast a strive"):
                return "free:" + price[1]
            if t.startswith("the mana value of a strive spell"):
                return "value:" + price[1]
    if name == "Brave the Wilds" and t.startswith("if you bargained brave"):
        return "bargain"
    if t.startswith("some instant and sorcery spells require additional targets if they're bargained"):
        return "bargain" if name in {"Brave the Wilds", "Troublemaker Ouphe", "Agatha's Champion", "Tenacious Tomeseeker"} else "shared:bargain"
    price = re.search(r"Splice onto (?:Arcane|instant or sorcery) ((?:\{[0-9WUBRG]+\})+)", text)
    if price:
        n = 2 if name == "Shifting Borders" else int(bool(re.search(r"\btarget\b", text.split("Splice onto")[0], re.I)))
        if t.startswith("you choose all targets for the spell after revealing cards"):
            return f"splice:{price[1]}:{n}"
        if t.startswith(("if the spell is countered, any cards you spliced", "any cards you splice onto a spell remain")):
            return f"counter:{price[1]}:{n}"
        if t.startswith("if all of the spell's targets are illegal"):
            return f"illegal:{price[1]}:{n}"
        if name == "Desperate Ritual" and t.startswith("desperate ritual isn't a mana ability"):
            return f"ritual:{price[1]}:0"
    madness = re.search(r"^Madness ((?:\{[0-9WUBRGX]+\})+)", text, re.M)
    if madness and name not in {"Violent Eruption", "Avacyn's Judgment", "Emrakul, the World Anew"}:
        if t.startswith("casting a spell with madness ignores"):
            return "timing:" + madness[1]
        if t.startswith("a spell cast for its madness cost is put onto the stack"):
            return "madness:" + madness[1]
