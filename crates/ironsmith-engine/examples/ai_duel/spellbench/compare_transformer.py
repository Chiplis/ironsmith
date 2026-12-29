"""Compare two arena runs on exactly the same paired deals."""
import json
from pathlib import Path
import sys

import numpy as np


def compare(before, after):
    changes = []
    for a, b in zip(before, after, strict=True):
        if any(a[k] != b[k] for k in ("pair", "seed", "seat", "bots")):
            raise ValueError("different arena schedules")
        if a["error"] or b["error"] or None in (a["winner"], b["winner"]):
            raise ValueError("incomplete comparison")
        changes.append(int(b["winner"] == b["seat"]) - int(a["winner"] == a["seat"]))
    for left, right in zip(before[::2], before[1::2], strict=True):
        if (left["seed"], left["pair"], left["seat"], right["seat"]) != (
                right["seed"], right["pair"], 0, 1):
            raise ValueError("expected swapped controllers on identical deals")
    deals = np.array(changes).reshape(-1, 2).mean(1)
    boot = np.random.default_rng(42).choice(deals, (20000, len(deals))).mean(1)
    return dict(gained=changes.count(1), dropped=changes.count(-1),
                unchanged=changes.count(0), delta=float(deals.mean()),
                ci=np.quantile(boot, [.025, .975]).tolist())


if __name__ == "__main__":
    print(json.dumps(compare(*[list(map(json.loads, Path(p).read_text().splitlines()))
                               for p in sys.argv[1:]])))
