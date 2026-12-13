"""Expand the priority network with features from compiled cards."""
import argparse
import json
import math
from pathlib import Path

SCHEMA = "ironsmith-card-features-v1"
PRIORITY = "ironsmith-card-priority-v1"
TYPES = "artifact battle conspiracy creature dungeon enchantment instant kindred land phenomenon plane planeswalker scheme sorcery vanguard".split()
# Priority uses the compiled face for mana value, printed stats and direct
# damage. Other heads keep their original 28-column inputs and weights.
MOVED = {15: ("mana_value", 6), 16: ("power", 6), 17: ("toughness", 6),
         20: ("direct_damage", 1), 21: ("direct_damage.amount", 6)}


def vocabulary(records):
    keys = {"type." + t for t in TYPES}
    keys.update(name for name, _ in MOVED.values())
    for item in records:
        x = item["features"]
        if (item["schema"] != SCHEMA or not isinstance(x, dict)
                or any(not k.strip() or type(v) not in (int, float) or not math.isfinite(v)
                       for k, v in x.items())):
            raise ValueError("invalid card feature record")
        keys.update(x)
    return sorted(keys)


def inputs(columns, context, features):
    return list(context) + [features.get(k, 0.) for k in columns]


def expand(base, records):
    if (base["schema"] != "ironsmith-duel-spells-v3" or "card_priority" in base
            or len(base["input"]) != 32 or any(len(w) != 28 for w in base["input"])
            or not base["checks"]):
        raise ValueError("expected a 28-input duel checkpoint without card_priority")
    columns = vocabulary(records)
    weights = []
    for old in base["input"]:
        row = old + [0.] * len(columns)
        for j, (key, scale) in MOVED.items():
            row[28 + columns.index(key)] = old[j] / scale
            row[j] = 0.
        weights.append(row)
    checks = []
    for row, expected in base["checks"]:
        if len(row) != 28:
            raise ValueError("expected a 28-input probe")
        features = {key: row[j] * scale for j, (key, scale) in MOVED.items()}
        checks.append([inputs(columns, row, features), expected])
    head = dict(schema=PRIORITY, features=SCHEMA, columns=columns, input=weights,
                bias=base["bias"], output=base["output"], checks=checks)
    return {**base, "card_priority": head}


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("base", type=Path)
    ap.add_argument("output", type=Path)
    ap.add_argument("profiles", type=Path, nargs="+")
    args = ap.parse_args()
    if args.output.resolve() in {p.resolve() for p in [args.base, *args.profiles]}:
        ap.error("choose a separate output checkpoint")

    def records():
        for path in args.profiles:
            with path.open() as f:
                for line in f:
                    yield json.loads(line)

    result = expand(json.loads(args.base.read_text()), records())
    args.output.write_text(json.dumps(result, allow_nan=False) + "\n")
    print(f'{len(result["card_priority"]["columns"])} card columns')


if __name__ == "__main__":
    main()

