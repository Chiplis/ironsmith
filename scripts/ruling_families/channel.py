"""Channel costs, split second, rebound and activation restrictions."""

import re


def select(row, card):
    r = row["comment"].replace("’", "'").lower().strip()
    name = row["card"]
    f = (card.get("card_faces") or [card])[0]
    text = f.get("oracle_text", "")
    if r.startswith(
        (
            "discarding the card is part of the cost to activate a channel",
            "if a channel ability requires a target",
        )
    ):
        # Supply the printed cost. For X, announce zero if the spell permits it.
        costs = re.findall(r"Channel — ((?:\{[WUBRGX0-9]+\})+)", text, re.I)
        if not costs:
            return None
        if r.startswith("if a") and name not in {
            "Bamboo Grove Archer",
            "Boseiju, Who Endures",
            "Colossal Skyturtle",
            "Eiganjo, Seat of the Empire",
            "Favor of Jukai",
            "Ironhoof Boar",
            "Jukai Preserver",
            "Mirrorshell Crab",
            "Moonsnare Prototype",
            "Otawara, Soaring City",
            "Roaring Earth",
            "Touch the Spirit Realm",
        }:
            return None
        return (
            "channel_cost:" if r.startswith("discard") else "channel_target:"
        ) + ",".join(costs)
    if "split second" in r and "split second" in text.lower():
        if r.startswith(
            (
                "after a spell with split second resolves",
                "players still get priority while",
                "casting a spell with split second won't affect",
                "if molten disaster was kicked",
            )
        ):
            return "lock"
        if r.startswith("split second doesn't stop triggered abilities"):
            return "trigger"
        if r.startswith("if the resolution of a triggered ability involves casting"):
            return "offer"
    if (
        (
            "rebound" in r
            or r.startswith(
                (
                    "casting the card again due to the delayed",
                    "if you cast a card from exile this way",
                )
            )
        )
        and ("Rebound" in text or name == "Cast Through Time")
        and (
            "Instant" in f.get("type_line", "")
            or "Sorcery" in f.get("type_line", "")
            or name == "Cast Through Time"
        )
    ):
        if r.startswith("if a spell with rebound that you cast from your hand"):
            return "counter"
        if r.startswith("rebound will have no effect on copies"):
            return "copy"
        if r.startswith(
            (
                "if you cast a spell with rebound from anywhere other",
                "if you cast a spell with rebound from any zone other",
                "if you cast a spell using the madness or suspend",
            )
        ):
            return "origin"
        if r.startswith(
            "if you cast a spell with rebound from your hand and it resolves"
        ):
            return "hand"
        if r.startswith("if you cast a card from exile this way"):
            return "recast"
        if r.startswith("casting the card again due to"):
            return "decline"
        if r.startswith("if a replacement effect") and "choose whether to apply" in r:
            return "replace"
        if r.startswith("as long as you cast a spell with rebound from your hand"):
            return "free"
    if r.startswith("activated abilities contain a colon"):
        if name in {
            "Arrest",
            "Arachnus Web",
            "Bound in Gold",
            "Demotion",
            "Desert's Hold",
            "Encrust",
            "Faith's Fetters",
            "Gelid Shackles",
            "Hold for Questioning",
            "Ice Cage",
            "Intercessor's Arrest",
            "Krasis Incubation",
            "Lawmage's Binding",
            "Nahiri's Binding",
            "One Thousand Lashes",
            "Petrify",
            "Planar Disruption",
            "Prison Sentence",
            "Prison Term",
            "Stasis Cocoon",
            "Stuck in Summoner's Sanctum",
            "Stupefying Touch",
            "Suppression Bonds",
            "Trapped in the Tower",
            "Volrath's Curse",
        }:
            return "aura_mana" if "mana abilities" in text else "aura"
        if name in {
            "Cursed Totem",
            "Linvala, Keeper of Silence",
            "Drana and Linvala",
            "Collector Ouphe",
            "Null Rod",
            "Stony Silence",
            "Karn, the Great Creator",
            "Damping Matrix",
            "Myrel, Shield of Argive",
            "Clarion Conqueror",
        }:
            return "lock_mana" if "mana abilities" in text else "lock_all"
    return None
