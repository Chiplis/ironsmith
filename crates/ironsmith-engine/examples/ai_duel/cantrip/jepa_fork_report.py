"""Summarize teacher-relative changes, resampling whole development deals."""

import argparse
from collections import Counter, defaultdict
import csv
import json
from pathlib import Path

import numpy as np

from jepa_features import digest


def summarize(rows, seeds, samples):
    by_deal = np.zeros((len(seeds), 3))
    for r in rows:
        if not r["gain"]:
            continue
        i = seeds[int(r["seed"])]
        effect = float(r["gain"])
        by_deal[i] += [1, effect > 0, effect < 0]
    observed, rescues, harms = map(int, by_deal.sum(0))
    draws = by_deal[samples].sum(1)
    draws = draws[draws[:, 0] > 0]
    delta = (draws[:, 1] - draws[:, 2]) / draws[:, 0]
    ci = np.quantile(delta, [0.025, 0.975]) if len(draws) else (None, None)
    return dict(
        decisions=len(rows),
        observed=observed,
        unresolved=len(rows) - observed,
        deals=int((by_deal[:, 0] > 0).sum()),
        rescues=rescues,
        harms=harms,
        unchanged=observed - rescues - harms,
        net=(rescues - harms) / observed if observed else None,
        lower95=ci[0],
        upper95=ci[1],
    )


def run(refs, folder):
    cfg = json.loads((folder / "settings.json").read_text())
    panel = json.loads((refs / "settings.json").read_text())
    if (
        cfg["schedule"] != digest(refs / "settings.json")
        or panel["split"] != "development"
    ):
        raise ValueError("expected development games")
    seeds = {g["seed"]: i for i, g in enumerate(panel["games"])}
    report = json.loads((folder / "result.json").read_text())
    families = defaultdict(list)
    keys = set()
    outcomes = Counter()
    with (folder / "changes.csv").open() as f:
        for r in csv.DictReader(f):
            if r["prefix"] in keys or int(r["seed"]) not in seeds:
                raise ValueError("duplicate or unknown intervention")
            keys.add(r["prefix"])
            family = (r["teacher"].split()[0], r["challenger"].split()[0])
            families[family].append(r)
            delta = float(r["gain"] or 0)
            outcomes[
                (
                    "unresolved"
                    if not r["gain"]
                    else "gain" if delta > 0 else "harm" if delta < 0 else "unchanged"
                )
            ] += 1
    if len(keys) != report["unique"] or dict(outcomes) != report["outcomes"]:
        raise ValueError("changed replay totals")
    draws = np.random.default_rng(115).integers(len(seeds), size=(10000, len(seeds)))
    stats = [
        dict(teacher=k[0], challenger=k[1], **summarize(v, seeds, draws))
        for k, v in sorted(families.items(), key=lambda item: -len(item[1]))
    ]
    with (folder / "decisions.csv").open("w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=list(stats[0]))
        w.writeheader()
        w.writerows(stats)
    return stats


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("refs", type=Path)
    p.add_argument("folder", type=Path)
    run(**vars(p.parse_args()))
