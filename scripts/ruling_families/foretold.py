"""Cast prices and windows. Use exact printed costs for mana-only offers."""
import re


def select(row, card):
    t = row["comment"].lower().replace("’", "'")
    text = card.get("oracle_text", "")
    if not text or card.get("card_faces"):
        return None
    for word in ("dash", "blitz", "spectacle", "miracle", "foretell", "encore"):
        if word not in t:
            continue
        price = re.search(r"^" + word.capitalize() + r" ((?:\{[0-9WUBRGX]+\})+)(?: \(|$)", text, re.M)
        if not price:
            continue
        if word in ("dash", "blitz"):
            if "Creature" not in card.get("type_line", ""):
                continue
            if t.startswith("if you choose to pay the " + word + " cost rather"):
                case = "response"
            elif t.startswith("if you pay the " + word + " cost to cast"):
                case = "departure"
            elif t.startswith("if a creature enters the battlefield as a copy of or becomes a copy of a creature whose " + word):
                if "Legendary" in card["type_line"] or re.search(r"^Haste\b", text, re.M):
                    continue
                case = "copy"
            elif t.startswith("you don't have to attack with the creature with blitz"):
                case = "optional"
            else:
                continue
        elif word == "spectacle":
            if t.startswith("a card's spectacle cost is the same"):
                case = "amount"
            elif t.startswith("in a multiplayer game, if an opponent loses life and later"):
                case = "left"
            elif t.startswith("spectacle cares only that an opponent lost life"):
                case = "recovered"
            elif t.startswith("spectacle doesn't change when you can cast"):
                case = "instant" if "Instant" in card["type_line"] else "main"
            else:
                continue
        elif word == "miracle":
            case = next((key for prefix, key in (
                ("if the card with miracle leaves your hand", "gone"),
                ("multiple card draws are always treated", "three"),
                ("you can cast a card for its miracle cost only", "decline"),
                ("you can reveal and cast a card with miracle on any turn", "both"),
                ("you cast the card with miracle during", "opponent"),
                ("you don't have to reveal a drawn card with miracle", "hidden"),
                ("you still draw the card, whether you use the miracle", "draw"),
            ) if t.startswith(prefix)), None)
            if not case:
                continue
        elif word == "foretell" and t.startswith("if you're casting a foretold card from exile for its foretell cost"):
            if row["card"] in {"Saw It Coming", "Iron Verdict", "Jarl of the Forsaken"}:
                continue
            case = "additional"
        elif word == "encore" and t.startswith("exiling the card with encore is a cost"):
            case = "cost"
        else:
            continue
        return f"{word}:{case}:{price[1]}"
    if row["card"] in {"Wire Surgeons", "Graywater's Fixer"}:
        if t.startswith("exiling the card with encore is a cost"):
            return "encore:grant:{2}"
        if "itself doesn't have encore" in t:
            return "encore:self:{2}"
