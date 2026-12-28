"""Search windows, exiled cards, and linked abilities."""
import re

from .partners import _partner, _routes, _text

# The object carrying the linked abilities gains an appropriate subtype
# in tribal scenarios. Its abilities and mana cost remain unchanged.
_DOUBLERS = {
    "Panharmonicon", "Elesh Norn, Mother of Machines", "Starfield Vocalist",
    "Virtue of Knowledge // Vantress Visions", "Yarok, the Desecrated",
    "Naban, Dean of Iteration", "Delney, Streetwise Lookout",
    "Annie Joins Up", "Twinflame Travelers", "Katara, the Fearless",
    "Traveling Chocobo",
}


def select(row, card):
    t = _text(row).lower()
    name = row["card"]
    if t.startswith("note that the target player searches their library") and "stranglehold" in t:
        label = _partner(card)
        if label:
            return f"partner:{_routes()[label]}:{label}"
    if t.startswith(("any player who has controlled a permanent with a hideaway ability",
                     "previously, permanents with hideaway entered",
                     "hideaway now causes you", '"hideaway n" means')):
        if name.startswith("Clive, Ifrit's Dominant"):
            return "shared:hide:4:1:untapped"
        oracle = card.get("oracle_text", "")
        counts = re.findall(r"hideaway (\d+)", oracle, re.I)
        if counts:
            tapped = "tapped" if "enters tapped" in oracle else "untapped"
            return f"hide:{counts[0]}:{len(counts)}:{tapped}"
    if name == "Watcher for Tomorrow":
        if t.startswith("if watcher for tomorrow leaves"):
            return "early"
        if t.startswith("you don't reveal the exiled card"):
            return "private"
    if t.startswith(("the card exiled by the ingest ability is exiled face up.",
                     "if the player has no cards in their library when the ingest ability resolves,")):
        return "ingest"
    if name in _DOUBLERS:
        if t.startswith("if a triggered ability is linked to a second ability, additional instances"):
            return "linked"
        if t.startswith("in some cases involving linked abilities,") and "elite arcanist" in t:
            return "sum"
    if name == "Aven Mindcensor" and t.startswith((
            "after the search is complete", "each search works", "for effects that check whether", "if an effect uses the word")):
        return "multiple" if "multiple cards" in t else "limit"
    if name == "Stranglehold" and t.startswith(("effects that instruct your opponents to reveal", "if an effect says")):
        return "optional" if "you may search" in t else "prohibit"
    if name == "Opposition Agent" and t.startswith("the cards found in the search will be exiled"):
        return "redirect"
    if name == "Grimoire Thief" and t.startswith(("once a player gains control", "once a player is allowed")):
        return "thief"
    if name == "Asmodeus the Archfiend" and t.startswith(("if asmodeus the archfiend leaves","if a card is exiled face-down")):
        return "draw"
    if name == "Colfenor's Plans" and t.startswith("if colfenor's plans leaves"):
        return "plans"
    if name == "Gonti, Lord of Luxury" and t.startswith("you may look at and cast that card"):
        return "gonti"
    if name == "Clone Shell" and t.startswith(("if you gain control", "as clone shell's second ability resolves")):
        return "shell"
