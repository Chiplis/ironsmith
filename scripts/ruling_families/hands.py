"""Draw replacements, individual draw triggers, cleanup and hand-size limits."""
import re


def select(row, card):
    text = row["comment"].lower().translate(str.maketrans("’“”", "'\"\""))
    name = row["card"]
    oracle = (card.get("card_faces") or [card])[0].get("oracle_text", "").lower()
    if "dredge" in text or "dredge" in oracle:
        d = re.search(r"^dredge (\d+)", oracle, re.M)
        if name == "The Necrobloom":
            d = re.search(r"^land cards in your graveyard have dredge (\d+)", oracle, re.M)
        if d:
            for prefix, key in (
                ("dredge can replace any card draw", "main"),
                ("if an effect puts a card into your hand without specifically", "put"),
                ("if you're drawing multiple cards, each draw is performed", "chain"),
                ("once you've announced that you're applying a card's dredge", "atomic"),
                ("one card draw can't be replaced by multiple dredge", "once"),
                ("you can't attempt to use a dredge ability", "short"),
            ):
                if text.startswith(prefix):
                    return f"dredge:{key}:{d[1]}"
    if re.search(r"^miracle ", oracle, re.M):
        for prefix in ("if an effect puts a card into your hand without using", "multiple card draws are always treated", "you can reveal and cast a card with miracle on any turn", "you don't have to reveal a drawn card with miracle", "you still draw the card, whether", "it's important to reveal a card with miracle before"):
            if text.startswith(prefix):
                return "miracle"
    if ('second card' in oracle and 'whenever' in oracle) and (
        "when the first card is drawn for" in text
        or ("when the first card was drawn" in text and "only once each turn" in text)
        or "after you draw whichever is the second one" in text
        or "not a card drawn" in text
    ):
        if "whenever an opponent draws their second card" in oracle:
            return "second:opponent"
        if "whenever you draw your second card" in oracle:
            return "second:you"
    if text.startswith(("if a player discards a card during their cleanup step due to", "an ability that triggers whenever you discard a card doesn't give you permission")) and "whenever you cycle or discard a card" in oracle:
        return "discard"
    if text.startswith("if multiple effects modify") and "hand size" in text:
        if "no maximum hand size" in oracle and " // " not in name and card.get("type_line") != "Sorcery":
            return "size:unlimited"
        if name in ("Doctor Octopus, Master Planner", "Necrodominance", "Null Profusion", "Recycle", "Twenty-Toed Toad"):
            return "size:fixed:" + str({"Doctor Octopus, Master Planner":8, "Necrodominance":5,"Twenty-Toed Toad":20}.get(name,2))
        if name in ("Gnat Miser", "Locust Miser"):
            return "size:opponent:" + ("1" if name == "Gnat Miser" else "2")
        if name in ("Thought Devourer", "Thought Eater", "Thought Nibbler", "Trusted Advisor", "Minamo Scrollkeeper"):
            return "size:change:" + str({"Thought Devourer":-4,"Thought Eater":-3,"Thought Nibbler":-2,"Minamo Scrollkeeper":1}.get(name,2))
    if name == "Jin-Gitaxias, Core Augur" and "maximum hand size" in text:
        return "jin"
