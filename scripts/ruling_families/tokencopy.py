"""Token-copy invariants. shared: checks replace the card's copy instruction
with the corresponding primitive. The other scenarios use the actual donor.
"""

import re

_QUOTES = str.maketrans("’“”", "'\"\"")
_X = re.compile(r"if the copied (?:creature|permanent|artifact|card) (?:has|had) \{x\} in its mana cost, x is (?:considered to be )?0\.")
_TOKEN = re.compile(r"if the copied (?:creature|permanent|artifact) is a token, .*original characteristics of that token")
_COPY = re.compile(r"if the copied (?:creature|permanent|artifact) is copying something else, .*token.*enter")
_ENTERS = re.compile(r'any (?:enters-the-battlefield|"enters"|enters) abilities of the copied (?:creature|permanent|artifact|card|token) will trigger')


def select(row, card):
    r = row["comment"].strip().lower().translate(_QUOTES)
    front = (card.get("card_faces") or [card])[0]
    t = front.get("oracle_text", "").lower()
    typ = front.get("type_line", "")
    if r.startswith("if a permanent becomes a copy of a saddled mount") and "Mount" in typ:
        return "mount"
    if r.startswith("being suspected isn't a copiable value"):
        return "suspect" if "Creature" in typ else "shared:suspect"
    if r.startswith("being solved is not part of a permanent's copiable values") and "Case" in typ:
        return "case"
    if r.startswith("if another creature becomes a copy of a leveler") and "level up" in t:
        return "level" if t.startswith("level up ") else "shared:level"
    if r.startswith("if another permanent enters the battlefield as a copy of a creature with ravenous") and "ravenous" in t:
        return "ravenous"
    if r.startswith("if a permanent enters the battlefield as a copy of a card with a backup ability") and "backup" in t:
        return "backup"
    if r.startswith("the tokens copy only what's on the original card. effects that modified") and "encore" in t:
        return "encore"
    if r.startswith("each token copies exactly what was printed on the original creature") and ("squad" in t or "myriad" in t):
        return "donor" if "Creature" in typ else "shared:printed"
    if r.startswith("the token copies exactly what was printed on the original creature") and "except it's a 1/1" in r and "offspring" in t:
        return "offspring" if "creature spells you cast gain offspring" not in t else "shared:offspring"
    if r.startswith(("the token is a zombie in addition to its other types", "the token copies exactly what was printed on the original card")):
        if "eternalize" in t:
            return "eternalize"
        if "embalm" in t:
            return "embalm"
    if r.startswith("although all the cards in the brothers' war that create powerstone tokens") and "copy of a powerstone token" in r:
        return "shared:powerstone"
    if r.startswith(("a token that enters the battlefield as a copy of a face-down creature is a face-up colorless 2/2", "the face-down characteristics of a permanent are copiable values.")) and "2/2" in r:
        return "shared:face_down"
    if _X.fullmatch(r):
        return "shared:x"
    if r.startswith(("the mana value of a token that isn't a copy of another object is 0.", "tokens that aren't a copy of something else don't have a mana cost.")):
        return "shared:mana"
    if _ENTERS.match(r) or r.startswith('if the card copied by the token had any "when [this permanent] enters the battlefield" abilities'):
        return "shared:token_entry" if "of the copied token" in r else "shared:entry"
    if r.startswith("in the rare case where the original creature is copying something else when the offspring ability resolves"):
        return "shared:nested_1"
    if _COPY.match(r) or r.startswith("if you choose to copy a creature token that's a copy of another creature"):
        return "shared:nested"
    if _TOKEN.match(r) or r.startswith(("the new creature token copies the characteristics of the original token", "the new token doesn't copy whether the original token is tapped")):
        return "shared:token"
    if ("copies exactly what was printed" in r or "copies only what's printed" in r) and "tapped or untapped" in r and "counters" in r and "token" in r:
        return "shared:printed"
    if r.startswith(("the tokens copy only what's on the original card. effects that modified", "the token copies exactly what was printed on the original card and nothing else.")) and ("previously on the battlefield" in r or "before it was put into" in r):
        return "shared:graveyard"
    return None
