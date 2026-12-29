"""Summarize complete seat-swapped pairs and preserve all scheduled games."""
from collections import Counter
import csv
import json
from math import comb
from pathlib import Path
import sys

import numpy as np


def summarize(rows):
    pairs = Counter()
    tally = Counter()
    telemetry = np.zeros(3, dtype=int)
    for left, right in zip(rows[::2], rows[1::2], strict=True):
        if (left["seed"], left["pair"]) != (right["seed"], right["pair"]):
            raise ValueError("unmatched deals")
        wins = 0
        complete = True
        for seat, row in enumerate((left, right)):
            if row["error"]:
                tally["errors"] += 1
                complete = False
                continue
            if row["seat"] != seat or row["belief"][seat ^ 1] != [0, 0, 0]:
                raise ValueError("incorrect challenger seat or modified baseline")
            telemetry += row["belief"][seat]
            if row["winner"] is None:
                tally["draws"] += 1
                complete = False
            elif row["winner"] == seat:
                wins += 1
                tally["wins"] += 1
            else:
                tally["losses"] += 1
        if complete:
            pairs[wins] += 1
    n = pairs.total()
    if not n:
        raise ValueError("no complete deals")
    boot = np.random.default_rng(42).multinomial(n, [pairs[i]/n for i in range(3)], 20000)
    scores = (boot[:, 1] + 2 * boot[:, 2]) / (2 * n)
    decisive = pairs[0] + pairs[2]
    tail = sum(comb(decisive, i) for i in range(min(pairs[0], pairs[2]) + 1))
    return dict(scheduled=len(rows), **tally, swept=pairs[2], split=pairs[1], lost=pairs[0],
                score=(2*pairs[2]+pairs[1])/(2*n), ci=np.quantile(scores, [.025, .975]).tolist(),
                p=min(1., 2*tail/2**decisive), probes_worlds_changes=telemetry.tolist())


if __name__ == "__main__":
    for path in map(Path, sys.argv[1:]):
        rows = list(map(json.loads, path.read_text().splitlines()))
        print(path, json.dumps(summarize(rows)))
        with path.with_suffix(".tsv").open("w") as out:
            writer = csv.writer(out, delimiter="\t", lineterminator="\n")
            writer.writerow("seed left right challenger winner probes worlds changes ms error".split())
            for i, r in enumerate(rows):
                writer.writerow([r["seed"], *r["pair"], i % 2, r["winner"],
                                 *r.get("belief", [[0]*3]*2)[i % 2], r.get("ms"), r["error"] or "-"])
