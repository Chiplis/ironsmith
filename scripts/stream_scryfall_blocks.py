import argparse
import datetime
import gzip
import json
from pathlib import Path


SUPPORTED_PAPER_FORMATS = (
    "commander",
    "standard",
    "modern",
    "legacy",
    "vintage",
)


def open_text_stream(path):
    path = Path(path)
    if path.suffix == ".gz":
        return gzip.open(path, "rt", encoding="utf-8")
    return path.open("r", encoding="utf-8")


def iter_json_array(path):
    decoder = json.JSONDecoder()
    buf = ""
    with open_text_stream(path) as f:
        # find array start
        while True:
            ch = f.read(1)
            if not ch:
                return
            if ch.isspace():
                continue
            if ch == "[":
                break
        while True:
            chunk = f.read(65536)
            if not chunk:
                return
            buf += chunk
            while True:
                buf = buf.lstrip()
                if not buf:
                    break
                if buf.startswith("]"):
                    return
                if buf.startswith(","):
                    buf = buf[1:]
                    continue
                try:
                    obj, idx = decoder.raw_decode(buf)
                except json.JSONDecodeError:
                    break
                yield obj
                buf = buf[idx:]


def iter_jsonl(path):
    with open_text_stream(path) as f:
        for line in f:
            line = line.strip()
            if line:
                yield json.loads(line)


def dump_format(path):
    """Return "array" for a JSON array dump, "jsonl" for one object per line."""
    with open_text_stream(path) as f:
        while True:
            ch = f.read(1)
            if not ch:
                return "jsonl"
            if not ch.isspace():
                return "array" if ch == "[" else "jsonl"


def iter_cards(path):
    """Stream cards from a Scryfall bulk dump in either array or JSONL form."""
    if dump_format(path) == "array":
        yield from iter_json_array(path)
    else:
        yield from iter_jsonl(path)


def pick_field(card, face, key):
    value = card.get(key)
    if value is not None:
        return value
    if face is not None:
        return face.get(key)
    return None


DIGITAL_ONLY_ORACLE_MARKERS = (
    "boon",
    "conjure",
    "double team",
    "draft",
    "heist",
    "incorporate",
    "intensity",
    "intensify",
    "perpetually",
    "seek",
    "specialize",
    "spellbook",
)

NON_PLAYABLE_TYPE_TOKENS = frozenset(
    {
        "token",
        "emblem",
        "plane",
        "scheme",
        "vanguard",
        "phenomenon",
        "conspiracy",
        "dungeon",
        "attraction",
        "contraption",
    }
)


def contains_marker_with_boundaries(text, marker):
    start = text.find(marker)
    while start != -1:
        before = text[start - 1] if start > 0 else ""
        after_index = start + len(marker)
        after = text[after_index] if after_index < len(text) else ""
        before_is_letter = before.isalpha()
        after_is_letter = after.isalpha()
        if not before_is_letter and not after_is_letter:
            return True
        start = text.find(marker, start + 1)
    return False


def has_digital_only_oracle_marker(oracle_text):
    lower = oracle_text.lower()
    return any(
        contains_marker_with_boundaries(lower, marker)
        for marker in DIGITAL_ONLY_ORACLE_MARKERS
    )


def type_line_tokens(type_line):
    normalized = (
        type_line.replace("—", " ")
        .replace("–", " ")
        .replace("/", " ")
        .replace(",", " ")
    )
    return {token.strip().lower() for token in normalized.split() if token.strip()}


def is_non_paper_print(card):
    games = card.get("games") or []
    if isinstance(games, list):
        normalized_games = {
            game.strip().lower() for game in games if isinstance(game, str) and game.strip()
        }
        if normalized_games and "paper" not in normalized_games:
            return True
    return bool(card.get("digital"))


def is_legal_in_supported_paper_format(card, formats=SUPPORTED_PAPER_FORMATS):
    legalities = card.get("legalities") or {}
    return any(legalities.get(fmt) in {"legal", "restricted"} for fmt in formats)


# download_scryfall_cards.py stamps this on cards that are previewed on
# Scryfall but not legal in any format yet; the build keeps them so lobbies can
# opt into playing them ("Allow unreleased cards").
UNRELEASED_MARKER = "ironsmith_unreleased"

UNRELEASED_EXCLUDED_SET_TYPES = frozenset(
    {"funny", "token", "memorabilia", "minigame", "alchemy", "treasure_chest", "vanguard"}
)

NON_PLAYABLE_LAYOUTS = frozenset(
    {
        "token",
        "double_faced_token",
        "emblem",
        "planar",
        "scheme",
        "vanguard",
        "art_series",
        "reversible_card",
    }
)


def is_marked_unreleased(card):
    return card.get(UNRELEASED_MARKER) is True


def is_unreleased_card(card, today=None):
    """A paper card Scryfall previews ahead of its release date, while every
    format still reports it as not legal. (Released cards that are legal
    nowhere, such as playtest cards, stay out.)

    Scryfall's "future" pseudo-format lists previewed cards that will be
    Standard legal on release, so it does not count as a format here."""
    legalities = card.get("legalities") or {}
    if any(
        value != "not_legal"
        for fmt, value in legalities.items()
        if fmt != "future"
    ):
        return False
    released_at = str(card.get("released_at") or "").strip()
    try:
        released = datetime.date.fromisoformat(released_at)
    except ValueError:
        return False
    today = today or datetime.datetime.now(datetime.timezone.utc).date()
    if released <= today:
        return False
    if "playtest" in (card.get("promo_types") or []):
        return False
    if is_non_paper_print(card) or card.get("oversized") or card.get("has_acorn"):
        return False
    if (card.get("border_color") or "").strip().lower() in {"silver", "gold"}:
        return False
    if (card.get("set_type") or "").strip().lower() in UNRELEASED_EXCLUDED_SET_TYPES:
        return False
    return (card.get("layout") or "").strip().lower() not in NON_PLAYABLE_LAYOUTS


def is_non_playable(card, type_line, oracle_text):
    border_color = (card.get("border_color") or "").strip().lower()
    if border_color == "silver":
        return True

    if card.get("has_acorn"):
        return True

    legalities = card.get("legalities") or {}
    if (
        legalities
        and all(value == "not_legal" for value in legalities.values())
        and not is_marked_unreleased(card)
    ):
        return True

    layout = (card.get("layout") or "").strip().lower()
    if layout in NON_PLAYABLE_LAYOUTS:
        return True

    if type_line:
        tokens = type_line_tokens(type_line)
        if tokens & NON_PLAYABLE_TYPE_TOKENS:
            return True

        # Jumpstart theme cards show up as "Type: Card".
        if type_line.strip().lower() == "card":
            return True

    if oracle_text and "Theme color" in oracle_text:
        return True
    if (
        oracle_text
        and has_digital_only_oracle_marker(oracle_text)
        and is_non_paper_print(card)
    ):
        return True

    return False


COLOR_INDICATOR_NAMES = {
    "W": "White",
    "U": "Blue",
    "B": "Black",
    "R": "Red",
    "G": "Green",
}


def format_color_indicator_line(color_indicator):
    """Return a "Color indicator: ..." metadata line for a Scryfall
    color_indicator list (CR 204), or None when there is none."""
    if not isinstance(color_indicator, list):
        return None
    names = [
        COLOR_INDICATOR_NAMES[letter]
        for letter in ("W", "U", "B", "R", "G")
        if letter in color_indicator
    ]
    if not names:
        return None
    return "Color indicator: " + ", ".join(names)


def build_block(card, *, include_excluded=False):
    faces = card.get("card_faces") or []
    face = faces[0] if faces else None

    name = card.get("name") or (face or {}).get("name")
    if not name:
        return None

    mana_cost = pick_field(card, face, "mana_cost")
    type_line = pick_field(card, face, "type_line")
    oracle_text = pick_field(card, face, "oracle_text")
    power = pick_field(card, face, "power")
    toughness = pick_field(card, face, "toughness")
    loyalty = pick_field(card, face, "loyalty")
    defense = pick_field(card, face, "defense")
    attraction_lights = pick_field(card, face, "attraction_lights")
    color_indicator = pick_field(card, face, "color_indicator")
    first_printed_set_name = card.get("first_printed_set_name")

    if not include_excluded and is_non_playable(card, type_line, oracle_text):
        return None

    lines = [f"Name: {name}"]
    if mana_cost:
        lines.append(f"Mana cost: {mana_cost}")
    if type_line:
        lines.append(f"Type: {type_line}")
    color_indicator_line = format_color_indicator_line(color_indicator)
    if color_indicator_line:
        lines.append(color_indicator_line)
    if first_printed_set_name:
        lines.append(f"First printed set: {first_printed_set_name}")
    if isinstance(attraction_lights, list) and attraction_lights:
        lines.append(
            "Attraction lights: "
            + ", ".join(str(light) for light in attraction_lights)
        )
    if power is not None and toughness is not None:
        lines.append(f"Power/Toughness: {power}/{toughness}")
    if loyalty is not None:
        lines.append(f"Loyalty: {loyalty}")
    if defense is not None:
        lines.append(f"Defense: {defense}")
    if oracle_text:
        lines.append(oracle_text)
    return "\n".join(lines)


def parse_args():
    parser = argparse.ArgumentParser(
        description="Stream playable Scryfall cards as parser input blocks."
    )
    parser.add_argument(
        "--cards",
        default="cards.json",
        help="Path to the cards JSON file (default: cards.json)",
    )
    return parser.parse_args()


def main():
    args = parse_args()
    path = Path(args.cards)
    for card in iter_json_array(path):
        block = build_block(card)
        if not block:
            continue
        print(block)
        print("---")


if __name__ == "__main__":
    main()
