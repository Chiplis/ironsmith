"""Paired native v115 self-play references for new opponents on held-out lists."""

import argparse
from collections import defaultdict
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import random
from jepa_features import digest
from jepa_intervene import MODE, trace
from jepa_league import unused
from jepa_worlds import manifest, read, save, Host


def schedule(seed, rotation):
    # Link each pair's left deck to a different right deck, within dataset
    # and format. Each mainboard still appears exactly once per panel.
    groups = defaultdict(list)
    for f, p, fmt in unused():
        groups[f, fmt].append(p)
    result = []
    for (f, fmt), pairs in sorted(groups.items()):
        if not 0 < rotation < len(pairs):
            raise ValueError("invalid rotation")
        for i, (a, _) in enumerate(pairs):
            b = pairs[(i + rotation) % len(pairs)][1]
            result.append((f, [a, b], fmt))
    random.Random(115).shuffle(result)
    return [
        dict(file=f, pair=p, format=fmt, seed=seed + 101 * i)
        for i, (f, p, fmt) in enumerate(result)
    ]


def references(out, workers, seed, rotation):
    games = schedule(seed, rotation)
    cfg = dict(
        seed=seed,
        rotation=rotation,
        mode=MODE,
        games=games,
        checksums={
            f: digest(f)
            for f in (
                "actor",
                "v115.json",
                "names.json",
                "train.json",
                "fresh.json",
                "shifted.json",
                "red.json",
                "focus.json",
                "schedule.json",
            )
        },
    )
    manifest(out, cfg)

    def play(i):
        g = games[i]
        path = out / f"{i:03}.json.gz"
        if path.exists():
            if read(path)["game"] != g:
                raise ValueError("stale result")
            return
        h = Host(g["file"], g["pair"], "115", MODE)
        try:
            rows, end = trace(h, g["seed"])
        finally:
            h.close()
        save(path, dict(game=g, rows=rows, end=end))
        print(i, g["format"], len(rows), end.get("error", "ok"), flush=True)

    with ThreadPoolExecutor(workers) as pool:
        list(pool.map(play, range(len(games))))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("out", type=Path)
    p.add_argument("--workers", type=int, default=3)
    p.add_argument("--seed", type=int, default=132500000)
    p.add_argument("--rotation", type=int, default=1)
    references(**vars(p.parse_args()))
