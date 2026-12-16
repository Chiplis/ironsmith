"""Deterministic six-format teacher panel for all v125 sizes."""

import sys, json, gzip, subprocess, random, time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from rollouts import pairs


def draws():
    decks = json.loads(Path("train.json").read_text())["decks"]
    rng = random.Random(125)
    panels = [tuple(p) for p in pairs]
    for x, y in pairs:
        pool = [
            i
            for i, d in enumerate(decks)
            if d["format"] == decks[x]["format"] and d["split"] == "train"
        ]
        panels.append(tuple(rng.sample(pool, 2)))
    return panels


def job(i):
    a, b = draws()[i % 48]
    f = Path("teacher") / f"{i:04}.json.gz"
    if f.exists():
        return
    seeds = [125000000 + 100 * i + j for j in range(6)]
    t = time.monotonic()
    with subprocess.Popen(
        [
            "./actor",
            "collect125",
            "train.json",
            str(a),
            str(b),
            "v115.json",
            "names.json",
        ],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        text=True,
    ) as proc:
        games = []
        for seed in seeds:
            print(seed, file=proc.stdin, flush=True)
            raw = proc.stdout.readline()
            if not raw:
                raise ValueError((i, seed, proc.wait()))
            g = json.loads(raw)
            assert g["seed"] == seed and g["pair"] == [a, b]
            games.append(g)
        proc.stdin.close()
        if proc.wait():
            raise ValueError(i)
    tmp = f.with_suffix(".tmp")
    with gzip.open(tmp, "wt", compresslevel=3) as out:
        json.dump(games, out, separators=(",", ":"))
    tmp.replace(f)
    print(
        i,
        sum(len(g["rows"]) for g in games if not g["error"]),
        sum(bool(g["error"]) for g in games),
        round(time.monotonic() - t, 2),
        flush=True,
    )


if __name__ == "__main__":
    Path("teacher").mkdir(exist_ok=True)
    with ThreadPoolExecutor(int(sys.argv[2])) as pool:
        list(pool.map(job, range(int(sys.argv[1]))))
