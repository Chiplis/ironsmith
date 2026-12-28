"""Granted miracles, first-draw reveal triggers, and copies of cards."""
import re


def select(row, card):
    name, text = row["card"], row["comment"]
    if name in ("Thought Reflection", "Mr. Spock, Science Officer", "Alhammarret's Archive",
                "Phial of Galadriel", "Sages of the Anima", "Teferi's Ageless Insight"):
        for prefix, case in (
            ("If two or more replacement effects would apply to a card-drawing", "order"),
            ("If a spell or ability causes you to draw multiple", "double"),
            ("If an effect would cause you to draw multiple", "repeat"),
            ("If a spell or ability causes you to put", "put"),
            ("If there are fewer than three cards in your library", "short"),
            ("This effect is mandatory. Even if there are no more creature cards", "mandatory"),
            ("The effects of multiple", "cumulative"),
            ("Similarly, the effects of the last abilities", "cumulative"),
            ("Because Teferi's Ageless Insight is legendary", "cumulative"),
            ("Any time you are instructed to draw more than", "empty"),
            ("If you somehow control more than one Phial", "phials"),
        ):
            if text.startswith(prefix):
                return "replace:" + case
        return None
    if text.startswith("If an effect copies a card rather than a spell (such as that of God-Eternal Kefnet)") and name in (
        "Kalamax, the Stormsire", "Ral, Storm Conduit", "Twinning Staff"
    ):
        return "watch"
    if name not in ("Aminatou, Veil Piercer", "Lorehold, the Historian",
                    "Inquisitor Eisenhorn", "God-Eternal Kefnet"):
        if text.startswith("Miracle is an alternative cost to cast"):
            m = re.search(r"^Miracle ((?:\{[0-9WUBRGX]+\})+)", card.get("oracle_text", ""), re.M)
            if m:
                return "native:" + m[1]
        return None
    for prefix, case in (
        ("If an effect puts a card into your hand without", "put"),
        ("If the card with miracle leaves", "gone"),
        ("If the card leaves your hand", "gone"),
        ("It's important to reveal", "identify"),
        ("Miracle is an alternative cost", "additional"),
        ("Multiple card draws", "three"),
        ("To determine the total cost of a spell", "tax"),
        ("You can cast a card for its miracle cost only", "decline"),
        ("You can cast the copy only", "decline"),
        ("You can reveal", "either"),
        ("You cast the card with miracle during", "timing"),
        ("You can cast the copy during", "timing"),
        ("You don't have to reveal", "hidden"),
        ("You still draw the card", "observer"),
        ("If you reveal a card this way, it remains revealed until", "public"),
        ("The copy is created in and cast from your hand", "origin"),
        ("If you somehow control more than one God-Eternal Kefnet", "twice"),
    ):
        if text.startswith(prefix):
            return case
