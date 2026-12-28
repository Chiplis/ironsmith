"""Face-down identity, provenance, privacy, and turn-up payments."""

import re


def _payment(cost):
    # Use just one legal hybrid option. For X choose zero.
    return "".join(
        sym.split("/")[0] for sym in re.findall(r"\{([^}]+)\}", cost) if sym != "X"
    )


def select(row, card):
    t = " ".join(row["comment"].lower().replace("’", "'").split())
    if not any(
        w in t for w in ("face down", "face-down", "face up", "face-up", "megamorph")
    ):
        return None
    oracle = card.get("oracle_text", "")
    if t.startswith("you must ensure that your face-down spells and permanents"):
        return "shared:order"
    if (
        t.startswith(
            (
                "if a double-faced card is manifested",
                "if a double-faced card is cloaked",
                "some previous magic sets feature double-faced cards",
            )
        )
        and "can't transform" in t
    ):
        if (
            card.get("layout") == "transform"
            and "Creature" in card["card_faces"][0]["type_line"]
        ):
            return "dfc:" + _payment(card["card_faces"][0]["mana_cost"])
        return "shared:dfc-cloak" if "is cloaked" in t else "shared:dfc"
    if t.startswith(
        (
            "any time you have priority, you can turn a manifested permanent",
            "to manifest a card, put it onto the battlefield face down",
        )
    ):
        return "shared:manifest"
    if t.startswith(
        (
            "to cloak a card, put it onto the battlefield",
            "any time you have priority, you can turn a cloaked permanent",
        )
    ):
        return "shared:cloak"
    if t.startswith("you can't look at face-down cards in exile unless"):
        return "shared:exile"
    if t.startswith(
        (
            "the player who controls a face-down permanent may look",
            "you can look at a face-down permanent you control",
            "you may look at face-down permanents you control",
            "your opponents can't look at the card they own that you manifested",
        )
    ):
        return "shared:owner"
    if (
        t.startswith("while controlling another player, you can see all cards")
        and "face-down" in t
    ):
        return "shared:control"
    if t.startswith(
        "there are no cards in this set that would turn a face-down instant"
    ) or t.startswith(
        "you might be unable to turn a face-down creature face up because it's an instant"
    ):
        return "shared:instant"
    if t.startswith("a face-down creature has no name, so it can't share"):
        return "shared:nameless"
    if t.startswith(
        (
            "megamorph is a variant",
            "morph lets you cast",
            "a disguise ability lets you cast",
            "any time you have priority, you may turn the face-down creature face up",
        )
    ):
        match = re.search(
            r"^(Megamorph|Disguise) ((?:\{[WUBRGX0-9/]+\})+)", oracle, re.M
        )
        if match:
            return match[1].lower() + ":" + _payment(match[2])
        if "Morph—Reveal a " in oracle:
            return "reveal"
