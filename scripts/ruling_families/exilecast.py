"""Foretell, fixed discovery thresholds, printed cascade and impulse draw."""
import re


def select(row, card):
    r = row["comment"].lower().replace("’", "'")
    text = card.get("oracle_text", "")
    if not text or card.get("card_faces"):
        return None
    if re.search(r"^Foretell \{", text, re.M):
        if r.startswith("because exiling a card with foretell from your hand is a special action"):
            return "special"
        # These casts need no targeting prompts or pre-existing targets.
        if not re.search(r"\btarget\b|additional cost|cast this spell only", text, re.I):
            if r.startswith("casting a foretold card from exile follows the timing rules"):
                return "instant" if "Instant" in card["type_line"] or "Flash" in text else "sorcery"
            if r.startswith("if you're casting a foretold card from exile for its foretell cost") and "mandatory additional costs" in r:
                return "surcharge"

    cascade = re.search(r"^Cascade\b", text, re.M) and card.get("cmc", 0) >= 3
    discover = re.search(r"\bdiscover ([1-9][0-9]*)\b", text, re.I)
    if cascade or discover:
        key = "cascade" if cascade else discover[1]
        if r == "you exile the cards face up. all players will be able to see them.":
            return f"visible:{key}"
        if r.startswith("the mana value of a split card is determined by the combined mana cost") and ("if cascade allows" if cascade else "if discover allows") in r:
            return f"split:{key}"
        if cascade:
            if r.startswith("cascade triggers when you cast the spell"):
                return "order:cascade"
            if r.startswith("if a spell with cascade is countered"):
                return "counter:cascade"
            if r.startswith("when the cascade ability resolves, you must exile cards"):
                return "decline:cascade"
            if r.startswith("due to a 2021 rules change to cascade"):
                return "faces:cascade"
            if r.startswith("each instance of cascade triggers and resolves separately"):
                return "multi:cascade"
        elif discover:
            if r.startswith("when you discover, you must exile cards"):
                return f"decline:{key}"
            if r.startswith("if you can't cast the discovered card"):
                return f"impossible:{key}"
            if r.startswith("if you discover an adventurer card"):
                return f"faces:{key}"

    if row["card"] in {"Act on Impulse", "Escape to the Wilds", "Light Up the Stage",
                       "Reckless Impulse", "Wrenn's Resolve", "Ignite the Future"}:
        if any(s in r for s in ("timing rules", "normal casting permissions", "doesn't change when", "only if you haven't played a land", "exiled face up")):
            return "impulse"
    return None
