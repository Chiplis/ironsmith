"""Export the headline deck pool through the normal IronSmith card compiler."""
import argparse
import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from catalog_decks import source, supported

POOL = ("Wildfire", "Rally", "Affinity", "Elves", "Spy", "Burn", "CawGates", "Faeries")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("kernel", type=Path)
    p.add_argument("cards", type=Path)
    p.add_argument("binary")
    p.add_argument("output", type=Path)
    args = p.parse_args()
    data = json.loads((args.kernel / "data/pauper_pool_v1.json").read_text())
    pool = {row["id"]: {card["name"]: card["count"] for card in row["mainboard"]["cards"]}
            for row in data["decks"] if row["id"] in POOL}
    needed = {card for deck in pool.values() for card in deck}
    # Spellbench uses ASCII aliases. Retain those names in both engines
    # so that the distilled features use the same card identifiers.
    aliases = {"Troll of Khazad-dûm": "Troll of Khazad-dum", "Lórien Revealed": "Lorien Revealed"}
    cards, links = {}, {}
    with args.cards.open() as f:
        for line in f:
            if line.lstrip().startswith("{"):
                c = json.loads(line.strip().rstrip(","))
                name = aliases.get(c["name"], c["name"])
                if name in needed and c["layout"] in ("normal", "saga", "class", "case", "prototype", "leveler"):
                    cards[name] = source(c).replace(c["name"], name)
                if c["layout"] not in ("transform", "adventure"):
                    continue
                front, back = c["card_faces"]
                name = front["name"]
                if name not in needed:
                    continue
                if c["layout"] == "adventure" and "Omen" not in back["type_line"]:
                    continue
                if back.get("color_indicator", []) not in ([], ["U"]):
                    continue
                cards[name], cards[back["name"]] = source(front), source(back)
                links[name] = dict(back=back["name"], transform=c["layout"] == "transform",
                                   blue=back.get("color_indicator") == ["U"])
    errors = supported(args.binary, cards)
    for name, link in links.items():
        if link["back"] in errors:
            errors[name] = errors[link["back"]]
    decks = []
    for name in POOL:
        mainboard = pool[name]
        bad = sorted(mainboard.keys() - (cards.keys() - errors.keys()))
        if bad or sum(mainboard.values()) != 60:
            print(f"Excluded {name} ({sum(mainboard.values())} cards), unsupported {bad}", file=sys.stderr)
            continue
        decks.append(dict(name=name, format="pauper", main=mainboard))
    print([d["name"] for d in decks])
    print(errors, file=sys.stderr)
    args.output.write_text(json.dumps(dict(decks=decks, cards=cards, links=links), sort_keys=True))


if __name__ == "__main__":
    main()
