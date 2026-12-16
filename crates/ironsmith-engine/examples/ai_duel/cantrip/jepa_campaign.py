"""Predeclared paired duels against native v115, with two held-out rotations."""

from collections import Counter, defaultdict
import random
from concurrent.futures import ThreadPoolExecutor
import argparse
import csv
from pathlib import Path
import json

import numpy as np
from evaluate import decks
from jepa_features import digest
from jepa_intervene import MODE, trace
from jepa_world_arena import schedule
from jepa_worlds import Host, manifest, read, save
from jepa_report import interval
from volume import draws


CONFIRMATIONS = ("confirm", "confirm2")


def next_panel():
    """Two disjoint matchings on the held-out pool, without prior pairings."""
    from jepa_league import unused

    groups = defaultdict(list)
    avoid = defaultdict(set)
    for file, pair, fmt in unused():
        groups[file, fmt].extend(pair)
        avoid[file].add(tuple(sorted(pair)))
    for g in games("validation") + games("confirm"):
        avoid[g["file"]].add(tuple(sorted(g["pair"])))
    result = []
    for seed in (180000000, 181000000):
        rng = random.Random(seed)
        deals = []
        for (file, fmt), ids in sorted(groups.items()):
            ids = sorted(ids)
            if len(ids) % 2 or len(set(ids)) != len(ids):
                raise ValueError("unpaired deck pool")
            for _ in range(100000):
                rng.shuffle(ids)
                pairs = list(zip(ids[::2], ids[1::2]))
                keys = {tuple(sorted(pair)) for pair in pairs}
                if keys.isdisjoint(avoid[file]):
                    avoid[file].update(keys)
                    deals.extend(
                        dict(file=file, format=fmt, pair=list(pair)) for pair in pairs
                    )
                    break
            else:
                raise ValueError("no available matching")
        rng.shuffle(deals)
        result.extend(dict(g, seed=seed + 101 * i) for i, g in enumerate(deals))
    return result


def games(split):
    if split == "confirm2":
        return next_panel()
    if split == "confirm":
        return schedule(170000000, 2) + schedule(171000000, 3)
    if split == "development":
        return [
            dict(
                seed=140000000 + 101 * i,
                file="train.json",
                pair=list(pair),
                format=decks("train.json")[pair[0]]["format"],
            )
            for i, pair in enumerate(draws())
        ]
    if split == "validation":
        return schedule(141000000, 1)
    raise ValueError("unrecognized schedule")


def settings(split):
    job = games(split)
    return dict(
        mode=MODE,
        split=split,
        games=job,
        checksums={
            str(f): digest(f)
            for f in (
                "actor",
                "names.json",
                "v115.json",
                "train.json",
                "fresh.json",
                "shifted.json",
            )
        },
    )


def references(split, folder, workers):
    if split in CONFIRMATIONS:
        raise ValueError("confirmation has no reference games, use --schedule-only")
    cfg = settings(split)
    manifest(folder, cfg)

    def run(i):
        dest = folder / f"{i:03}.json.gz"
        g = cfg["games"][i]
        if not dest.exists():
            h = Host(g["file"], g["pair"], "115", MODE)
            try:
                rows, end = trace(h, g["seed"])
            finally:
                h.close()
            save(dest, dict(game=g, rows=rows, end=end))
        item = read(dest)
        if item["game"] != g:
            raise ValueError("wrong deal")
        print(
            i,
            g["format"],
            len(item["rows"]),
            item["end"].get("error", "ok"),
            flush=True,
        )

    with ThreadPoolExecutor(workers) as pool:
        list(pool.map(run, range(len(cfg["games"]))))


def score(records):
    pairs = []
    groups = Counter()
    for i in range(0, len(records), 2):
        u, v = records[i : i + 2]
        if (u["seat"], v["seat"]) != (0, 1) or u["seed"] != v["seed"]:
            raise ValueError("unmatched seats")
        wins = 0
        for r in (u, v):
            if r["error"]:
                groups["errors"] += 1
            elif r["winner"] is None:
                groups["draws"] += 1
            elif r["winner"] == r["seat"]:
                wins += 1
                groups["wins"] += 1
            else:
                groups["losses"] += 1
        pairs.append(wins / 2)
    return dict(games=len(records), outcomes=groups, **interval(np.asarray(pairs)))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("split", choices=("development", "validation", *CONFIRMATIONS))
    parser.add_argument("folder", type=Path)
    parser.add_argument("--workers", type=int, default=5)
    parser.add_argument("--schedule-only", action="store_true")
    args = parser.parse_args()
    if args.schedule_only:
        manifest(args.folder, settings(args.split))
    else:
        references(args.split, args.folder, args.workers)
