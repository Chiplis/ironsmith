"""Encoded spell copies and typed cycling searches."""
import re


def select(row, card):
    text = row["comment"].lower().replace("’", "'")
    oracle = card.get("oracle_text", "").lower()
    if "cipher" in oracle:
        for prefix, key in (
            ("if a creature with an encoded card deals combat damage to more", "two"),
            ("if another player gains control of the creature, that player will control the triggered ability", "steal"),
            ("if the creature leaves the battlefield, the exiled card will no longer be encoded", "leave"),
            ("if the spell with cipher doesn't resolve", "counter"),
            ("if you choose not to cast the copy", "decline"),
            ("if you want to encode the card with cipher onto a noncreature", "creature"),
            ("the copy of the card with cipher is created", "exile"),
            ("the exiled card with cipher grants a triggered ability", "remove"),
            ("the spell with cipher is encoded", "encode"),
            ("you cast the copy of the card with cipher during", "timing"),
            ("you choose the creature as the spell resolves. the cipher ability doesn't target", "shroud"),
        ):
            if text.startswith(prefix):
                return key
    if text.startswith(("unlike the normal cycling ability,", "a landcycling ability lets you search for any card", "you may only activate one landcycling ability")):
        kinds = re.findall(r"(?:^|, )(basic land|artifact land|mountain|forest|island|swamp|plains|wizard|artifact)cycling ",oracle,re.M)
        if kinds:
            return "type:" + ":".join(kinds)
    if text.startswith(("you can cycle this card even if there are no legal targets",
                        "you can cycle this card even if there are no targets",
                        "you can cycle a card even if it has a triggered ability")):
        if "when you cycle" in oracle and "target" in oracle and "any target" not in oracle and "target player" not in oracle and "target opponent" not in oracle and "up to" not in oracle and "target card from a graveyard" not in oracle:
            return "no_target"
    if text.startswith(("some cards with cycling have an ability that triggers",
                        "triggered abilities from cycling a card and the cycling ability itself aren't spells.")):
        if "whenever you cycle" in oracle:
            return "observe"
