"""Collect end-of-turn v115 self-play at exactly the search evaluator's input."""

from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor, as_completed
import argparse
import itertools
import json
from pathlib import Path
import random
import subprocess
from jepa_worlds import manifest, read, save
from jepa_features import digest

MODE = "boundaries-policy-full125"
FORMATS = ("legacy", "modern", "pauper", "pioneer", "standard", "vintage")


def schedule(repeats):
    if not 1 <= repeats <= 32:
        raise ValueError("bad number of repeats")
    ds = json.loads(Path("train.json").read_text())["decks"]
    decks = defaultdict(list)
    seen = set()
    for i, d in enumerate(ds):
        if d["split"] != "train" or d["format"] not in FORMATS:
            continue
        key = tuple(sorted(d["main"].items()))
        if key not in seen:
            decks[d["format"]].append(i)
            seen.add(key)
    rng = random.Random(18342)
    pairs = []
    for fmt in FORMATS:
        pool = decks[fmt]
        if len(pool) < 6:
            raise ValueError("missing training lists")
        rng.shuffle(pool)
        unseen = set(pool[:4])
        for a, b in itertools.combinations(pool, 2):
            fold = int(a in unseen) + int(b in unseen)
            pairs.append(dict(pair=[a, b], fold=fold, format=fmt))
    rng.shuffle(pairs)
    return [
        dict(
            pair=g["pair"][::direction],
            fold=g["fold"],
            format=g["format"],
            seeds=[210000000 + 100 * (i * 2 + j) + k for k in range(repeats)],
        )
        for j, direction in enumerate((1, -1))
        for i, g in enumerate(pairs)
    ]


def check(game, job, seed):
    if game["seed"] != seed or game["pair"] != job["pair"]:
        raise ValueError("unexpected teacher deal")
    last = -1
    for t in game["turns"]:
        if (
            t["turn"] <= last
            or len(t["x"]) != 2
            or any(not isinstance(x, str) or not x.startswith("04") for x in t["x"])
        ):
            raise ValueError("misaligned teacher views")
        last = t["turn"]
    if ("winner" in game["end"]) == ("error" in game["end"]):
        raise ValueError("invalid outcome")


def collect(root, workers, repeats):
    folder = root / "boundaries"
    actor = root / "actor-boundary"
    jobs = schedule(repeats)
    cfg = dict(
        jobs=jobs,
        mode=MODE,
        actor=digest(actor),
        collector=digest(__file__),
        files={f: digest(f) for f in ("v115.json", "train.json", "names.json")},
    )
    manifest(folder, cfg)

    def play(i):
        job = jobs[i]
        path = folder / f"{i:04}.json.gz"
        if not path.exists():
            raw = subprocess.run(
                [
                    actor,
                    MODE,
                    "train.json",
                    *map(str, job["pair"]),
                    "v115.json",
                    "names.json",
                ],
                text=True,
                input="".join(f"{s}\n" for s in job["seeds"]),
                capture_output=True,
                check=True,
            )
            data = [json.loads(r) for r in raw.stdout.splitlines()]
            for game, seed in zip(data, job["seeds"], strict=True):
                check(game, job, seed)
            save(path, data)
        data = read(path)
        for game, seed in zip(data, job["seeds"], strict=True):
            check(game, job, seed)
        return Counter(
            games=len(data),
            errors=sum("error" in g["end"] for g in data),
            states=sum(len(g["turns"]) * 2 for g in data if "winner" in g["end"]),
        )

    totals = Counter()
    with ThreadPoolExecutor(workers) as pool:
        for n, task in enumerate(
            as_completed([pool.submit(play, i) for i in range(len(jobs))]), 1
        ):
            totals.update(task.result())
            if n <= 5 or n % 10 == 0 or n == len(jobs):
                print(n, len(jobs), dict(totals), flush=True)
    (folder / "result.json").write_text(json.dumps(totals, indent=2) + "\n")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("--workers", type=int, default=6)
    p.add_argument("--repeats", type=int, default=4)
    collect(**vars(p.parse_args()))
