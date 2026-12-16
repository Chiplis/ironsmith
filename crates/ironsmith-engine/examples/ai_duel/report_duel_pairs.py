"""Reconstruct which deck each candidate piloted in a seeded two-seat trial."""

from collections import Counter, defaultdict
from pathlib import Path
import argparse, json
from strategy_bench import deck_at


def records(files):
    for path in files:
        with path.open() as f:
            for line in f:
                yield json.loads(line)


def index(g):
    if g["error"] is not None or g["winner"] not in (0, 1) or g.get("probe", 0) != 0:
        raise ValueError("expected completed, unmodified tournament games")
    pair = tuple(g["pair"])
    seed = g["seed"]
    if (
        len(pair) != 2
        or min(pair) < 0
        or pair[0] == pair[1]
        or not isinstance(seed, int)
        or seed < 0
    ):
        raise ValueError("invalid deck pair or seed")
    return pair, seed


def summary(decks, baseline, candidates):
    control = {}
    for g in baseline:
        key = index(g)
        if g["seat"] != 2 or key in control:
            raise ValueError("duplicate or invalid control")
        control[key] = g["winner"]
    seen = set()
    groups = defaultdict(Counter)
    flips = []
    for g in candidates:
        pair, seed = index(g)
        p = g["seat"]
        if (pair, seed) not in control or (pair, seed, p) in seen:
            raise ValueError("unpaired or duplicate candidate")
        seen.add((pair, seed, p))
        # pair is the command-line order. The engine reverses it on odd seeds.
        idx = deck_at(pair, seed, p)
        deck = decks[idx]
        win = g["winner"] == p
        old = control[pair, seed] == p
        delta = int(win) - int(old)
        if delta:
            flips.append(
                dict(
                    seed=seed,
                    pair=list(pair),
                    seat=p,
                    index=idx,
                    deck=deck["name"],
                    delta=delta,
                )
            )
        for label in (
            "all",
            deck["style"],
            "list" + str(idx),
            deck["format"],
            "seat" + str(p),
        ):
            groups[label].update(
                n=1,
                won=win,
                prior=old,
                gain=delta > 0,
                loss=delta < 0,
                swapped=seed & 1,
            )
    if not control or len(seen) != 2 * len(control):
        raise ValueError("need both seats for each control")
    return dict(
        table={k: dict(v) for k, v in groups.items()},
        flips=sorted(flips, key=lambda g: (g["seed"], g["pair"], g["seat"])),
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("manifest", type=Path)
    p.add_argument("--control", type=Path, nargs="+", required=True)
    p.add_argument("--candidate", type=Path, nargs="+", required=True)
    a = p.parse_args()
    print(
        json.dumps(
            summary(
                json.loads(a.manifest.read_text())["decks"],
                records(a.control),
                records(a.candidate),
            ),
            indent=2,
        )
    )
