"""Partner-with gameplay and the separate web-session commander-pair plan.

From the workspace root, run python3 scripts/ruling_families/partners.py SNAPSHOT
then cargo test -p ironsmith-web-session --lib partners_deck_corpus -- --ignored --nocapture.
The format legality cases use Node to check the public lobby format validator.
Pass output/rulings-partners-deck to the usual rulings report.
"""

import argparse
from functools import cache
import json
from pathlib import Path
import re


def _text(row):
    return row["comment"].strip().translate(str.maketrans("’“”", "'\"\""))


def _partner(card):
    match = re.search(r"^Partner with ([^\n(]+)", card.get("oracle_text", ""), re.M)
    return match.group(1).strip() if match else None


@cache
def _routes():
    path = Path(__file__).resolve().parents[2] / "web/ui/public/cards/index.json"
    return {r["name"]: r["route"] for r in json.loads(path.read_text())["cards"]}


def select(row, card):
    text = _text(row)
    if text.startswith(('"Partner with [name]" represents two abilities. The first is a triggered ability',
                        'The triggered ability of the "partner with" keyword still triggers in a Commander game')):
        partner = _partner(card)
        if partner:
            route = _routes()[partner]
            kind = "commander" if text.startswith("The triggered") else "search"
            return f"{kind}:{route}:{partner}"
    if (text.startswith("If you control a Background that grants an ability to commander creatures you own")
            and "Background" in card["type_line"]
            and "Commander creatures you own have" in card.get("oracle_text", "")):
        return "grant-both"
    return None


def select_deck(row, card):
    text = _text(row)
    if text.startswith("Both commanders start in the command zone, and the remaining 98 cards"):
        return "setup-draft" if "58 cards" in text else "setup"
    if text.startswith(("Choose a Background is a variant of the partner ability.",
                        "You can choose two commanders that are the same color or colors.")):
        return "background-same" if text.startswith("You") else "background"
    if text.startswith("You can choose two commanders with partner that are the same color or colors."):
        return "partner"
    if text.startswith(("Although Doctor's companion is a new variant",
                        "The Doctor's companion ability allows you to have two commanders")):
        return "doctor"
    if text.startswith('You can have two commanders if each one has "Partner—Character select.'):
        return "character-select"
    if _partner(card):
        if text.startswith('A nonlegendary creature can\'t be your commander'):
            return "nonlegendary"
        if text.startswith(('The second ability represented by the "partner with [name]" keyword',
                            'A creature with a "partner with" ability can\'t partner')):
            return "named"
    return None


def pairs(kind, card, cards):
    """Expected results are independent of the compiled pairing annotations."""
    wildcard = "Yoshimaru, Ever Faithful"
    plain = "Isamaru, Hound of Konda"
    if kind.startswith("setup"):
        text = card["oracle_text"]
        if "Doctor's companion" in text:
            return pairs("doctor", card, cards)
        if _partner(card):
            return pairs("named", card, cards)
        if "Partner—Character select" in text:
            return pairs("character-select", card, cards)
        if "Choose a Background" in text or "Background" in card["type_line"]:
            return pairs("background", card, cards)
        if not re.search(r"^Partner(?:$| )", text, re.M):
            raise ValueError(card["name"])
        other = wildcard if card["name"] != wildcard else "Reyhan, Last of the Abzan"
        return [(other, True), (plain, False)]
    if kind == "doctor":
        return [("The Fourth Doctor", True), ("Morophon, the Boundless", False),
                (wildcard, False), (plain, False)]
    if kind in ("named", "nonlegendary"):
        return [(_partner(card), kind == "named"), (wildcard, False), (plain, False)]
    if kind == "character-select":
        other = next(c["name"] for c in cards.values() if c["name"] != card["name"]
                     and "Partner—Character select" in c["oracle_text"])
        return [(other, True), (wildcard, False), (plain, False)]
    if kind == "partner":
        # The pairing predicate checks keyword eligibility, not singleton rules.
        # A second copy is allowed for the Commander Draft example.
        return [(card["name"], True), (plain, False), ("Acolyte of Bahamut", False)]
    background = "Background" in card["type_line"]
    candidates = [c for c in cards.values() if c["name"] != card["name"] and (
        "Choose a Background" in c["oracle_text"] if background
        else "Background" in c["type_line"] and "Legendary" in c["type_line"]
    )]
    # Faceless One can choose its partner's color before the game.
    other = next(c for c in candidates if c["colors"] == card["colors"] or card["name"] == "Faceless One")
    return [(other["name"], True), (wildcard, False), (plain, False)]


def main():
    parser = argparse.ArgumentParser(description="Generate commander-pair fixtures")
    parser.add_argument("snapshot", type=Path)
    snapshot = parser.parse_args().snapshot
    root = Path(__file__).resolve().parents[2]
    out = root / "output/rulings-partners-deck"
    out.mkdir(parents=True, exist_ok=True)
    routes = _routes()
    cards = {}
    with (root / "cards.json").open() as src:
        for line in src:
            if line.lstrip().startswith("{"):
                c = json.loads(line.rstrip(",\r\n"))
                if c["layout"] == "normal":
                    cards[c["name"]] = {k: c.get(k, "") for k in
                                         ("name", "type_line", "colors", "oracle_text", "oracle_id")}

    def spec(name):
        return {"name": name, "route": routes[name]}

    count = 0
    with snapshot.open() as src, (out / "plan.tmp").open("w") as plan:
        for i, line in enumerate(src, 1):
            row = json.loads(line)
            card = cards.get(row["card"])
            if not card or row["source"] != "wotc":
                continue
            kind = {
                "Grist, the Hunger Tide": "eligibility",
                "God-Eternal Oketra": "white-identity",
                "Fallaji Wayfarer": "green-identity",
            }.get(card["name"]) if row["comment"].startswith((
                "Grist, the Hunger Tide can be your commander",
                "In the Commander format, a commander's color identity isn't affected",
                "Fallaji Wayfarer's color identity is green.",
            )) else None
            if 'ignore the "singleton" rule in formats like Commander' in row["comment"].translate(
                str.maketrans("“”", '""')
            ):
                kind = "singleton"
            if row["comment"].startswith("Other than the casting restriction, the legendary supertype") and (
                "no more than four of any with the same name" in row["comment"]
            ):
                kind = "legendary-copies"
            if (card["name"] in {"Templar Knight", "Shadowborn Apostle"}
                    and '"four-of" rule' in _text(row) and "format legality" in _text(row)):
                kind = "format-legality"
            if card["name"] in ("Wastes", "Snow-Covered Wastes") and "as many of them as you like in your Constructed decks" in _text(row):
                kind = "basic-copies"
            if card["name"] == "Faceless One" and "It does not allow you to have three commanders." in _text(row):
                kind = "two-background-roles"
            if kind:
                row.update(id=i, scenario=kind, subject=spec(card["name"]), pairs=[])
                print(json.dumps(row), file=plan)
                count += 1
                continue
            kind = select_deck(row, card)
            if not kind:
                continue
            if card["oracle_id"] != row["oracle_id"]:
                raise ValueError(f"Stale card mapping for row {i}")
            row.update(id=i, scenario=kind, subject=spec(card["name"]),
                       pairs=[{"other": spec(other), "legal": expected}
                              for other, expected in pairs(kind, card, cards)])
            print(json.dumps(row), file=plan)
            count += 1
    (out / "plan.tmp").replace(out / "plan.jsonl")
    print(f"Planned {count} commander pairing rulings")


if __name__ == "__main__":
    main()
