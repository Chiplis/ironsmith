"""Chapter timing checks. Expected thresholds come from the printed front face."""

import re

_NUMERALS = ("I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X")


def select(row, card):
    text = row["comment"].lower().replace("’", "'")
    if "saga" not in text and "chapter" not in text:
        return None
    front = (card.get("card_faces") or [card])[0]
    if "Saga" not in front.get("type_line", ""):
        return None
    chapters = {}
    for line in front.get("oracle_text", "").splitlines():
        symbols = re.match(r"^([IVX]+(?:, [IVX]+)*) — (.+)", line)
        if symbols:
            for key in symbols[1].split(", "):
                if key not in _NUMERALS:
                    return None
                chapters[_NUMERALS.index(key) + 1] = symbols[2]
    if not chapters or set(chapters) != set(range(1, max(chapters) + 1)):
        return None
    last = max(chapters)
    # Use a freely stackable chapter for tests about stack lifetime and order.
    probe = next((i for i, body in chapters.items() if "target" not in body), 1)
    if text.startswith("as a saga with read ahead enters"):
        return f"read:{last}"
    if text.startswith("as a saga enters"):
        return f"entry:{last}"
    if text.startswith("each symbol on the left of a saga"):
        return f"stack:{probe}"
    if text.startswith("a chapter ability doesn't trigger if a lore counter"):
        return f"cross:{last}"
    if text.startswith(
        ("removing lore counters won't", "if counters are removed from a saga")
    ):
        return f"remove:{last}"
    if text.startswith("once a chapter ability has triggered"):
        return f"independent:{probe}"
    if text.startswith("if multiple chapter abilities trigger"):
        return f"order:{probe}"
    if text.startswith("once the number of lore counters on a saga"):
        return f"sacrifice:{last}"
    if "a saga that somehow loses all of its chapter abilities" in text:
        return f"blank:{last}"
    if "not a double-faced card" in text or "isn't a double-faced card" in text:
        if (
            "battlefield transformed" in text
            and "return" in chapters[last]
            and "transformed" in chapters[last]
        ):
            return f"single:{last}"
    return None
