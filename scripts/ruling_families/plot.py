"""Plot actions and temporary play permissions. Shared probes are labeled."""

import re


_DIRECT = {"Act on Impulse", "Escape to the Wilds", "Light Up the Stage",
           "Reckless Impulse", "Wrenn's Resolve", "Ignite the Future"}


def select(row, card):
    text = row["comment"].lower().replace("’", "'")
    oracle = card.get("oracle_text", "")
    if "plot" in text:
        if text.startswith(("plot abilities are written", "exiling a card using its plot ability")):
            match = re.search(r"^Plot ((?:\{(?:\d+|[WUBRG])\})+)(?: |$)", oracle, re.M)
            action = "window" if text.startswith("plot abilities") else "action"
            if match:
                return f"{action}:{match[1]}"
            if "plot" in oracle.lower():
                return f"shared:{action}:{{3}}{{G}}"
        if text.startswith("if a plotted card has {x} in its mana cost"):
            return "shared:x"
        if text.startswith("if you're casting a plotted card from exile without paying its mana cost"):
            return "shared:prices"
        if text.startswith("if an instant or a card with flash is plotted this way"):
            return "shared:instant"
        if text.startswith("you can't cast a plotted card on the same turn") and (
            not re.search(r"^Plot (?:\{|—)", oracle, re.M)
            or re.search(r"\btarget\b|additional cost", oracle, re.I)
        ):
            return "shared:later"
        return None

    if "exil" not in text and (
        "exil" not in oracle.lower() or "graveyard" in text
        or re.search(r"(?:cast|play).*from your graveyard", oracle, re.I)
    ):
        return None
    direct = row["card"] in _DIRECT
    # The named spells' straightforward timing rows are in exilecast.py.
    if direct and any(x in text for x in ("timing rules", "normal casting permissions",
                                         "doesn't change when", "only if you haven't played a land",
                                         "exiled face up")):
        return None
    if text.startswith(("casting an exiled card causes it to leave exile.",
                        "playing an exiled card causes it to leave exile.")):
        kind = "once"
    elif re.search(r"(?:don't play|not played|not cast).{0,65}remain(?:s)? (?:in exile|exiled)", text):
        kind = "expire"
    elif (
        "land card" in text or "sorcery" in text or "creature card" in text
    ) and (
        "you pay all costs and follow all" in text
        or "doesn't change when you can" in text
        or "follow all applicable timing rules" in text
        or "follow the normal timing permissions" in text
        or "follows the normal rules for playing" in text
        or "follow all normal timing rules" in text
    ) and "without paying" not in text and "ignor" not in text:
        kind = "timing"
    else:
        return None
    if direct:
        return f"{kind}:" + ("eot" if row["card"] == "Act on Impulse" else "next")
    if "until the end of your next turn" in oracle.lower():
        duration = "next"
    elif "this turn" in oracle.lower() or "until end of turn" in oracle.lower() or "junk token" in text:
        duration = "eot"
    elif kind != "expire":
        duration = "eot"  # Representative permission for the timing clause.
    else:
        return None
    return f"shared:{kind}:{duration}"
