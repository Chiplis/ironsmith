"""Plan opening-hand ordering checks for the actual web-session pregame loop.

Run cargo test -p ironsmith-web-session --lib opening_ruling_corpus -- --ignored --nocapture
and include output/rulings-opening in the combined rulings report.
"""
import argparse
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "output"
NOTE = ('A player\'s "opening hand" is the hand of cards the player has after all players '
        "have taken mulligans. If players have any cards in hand that allow actions to be taken "
        "with them from a player's opening hand, the starting player takes all such actions "
        "first in any order, followed by each other player in turn order. Then the first turn begins.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("snapshot", type=Path, nargs="?", default=OUT / "wotc-rulings-20261227.jsonl")
    args = parser.parse_args()
    index = json.loads((ROOT / "web/ui/public/cards/index.json").read_text())["cards"]
    routes = {row["name"]:row["route"] for row in index}
    directory = OUT / "rulings-opening"
    directory.mkdir(exist_ok=True, parents=True)
    count = 0
    with args.snapshot.open() as source, (directory / "plan.tmp").open("w") as out:
        for i,line in enumerate(source, 1):
            row = json.loads(line)
            if not row["card"] or row["source"] != "wotc":
                continue
            powder = False
            if row["card"] == "Serum Powder":
                if row["comment"].startswith("The cards in your hand are exiled for the rest"):
                    powder = "powder-exile"
                elif row["comment"].startswith("You can use Serum Powder"):
                    powder = "powder-mulligan"
            if not powder and row["comment"].translate(str.maketrans("’“”", "'\"\"")) != NOTE:
                continue
            row.update(id=i, route=routes[row["card"]], scenario=powder or "order")
            print(json.dumps(row),file=out)
            count += 1
    (directory / "plan.tmp").replace(directory / "plan.jsonl")
    print("Opening hand rulings",count)


if __name__ == "__main__":
    main()
