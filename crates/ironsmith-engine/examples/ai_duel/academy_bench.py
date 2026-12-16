"""Run or summarize a frozen two-seat league and one-turn mechanics regression suite."""

from pathlib import Path
import argparse
import json
import hashlib
import subprocess
import random
from concurrent.futures import ThreadPoolExecutor
from collections import Counter, defaultdict


def read(path):
    return json.loads(path.read_bytes())


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run(binary, base, candidate, source, jobs, dest, workers):
    if len(set(seed for _, _, seed in jobs)) != len(jobs):
        raise ValueError("duplicate seed")
    dest.mkdir()
    hashes = {
        str(p): digest(p)
        for p in [
            binary,
            base,
            candidate,
            *sorted({source / name for name, _, _ in jobs}),
        ]
    }
    manifest = dict(model=candidate.name, rival=base.name, jobs=jobs, hashes=hashes)
    (dest / "manifest.json").write_text(json.dumps(manifest))

    def game(job):
        name, pair, seed = job
        request = "".join(json.dumps([seed, seat, 0]) + "\n" for seat in (0, 1))
        result = subprocess.run(
            [
                str(binary.resolve()),
                "tournament",
                str(source / name),
                *map(str, pair),
                str(base),
                str(candidate),
            ],
            input=request,
            check=True,
            capture_output=True,
            text=True,
            timeout=1800,
        )
        rows = [json.loads(x) for x in result.stdout.splitlines()]
        validate(rows, pair, seed)
        (dest / f"{seed}.jsonl").write_text(result.stdout)

    with ThreadPoolExecutor(workers) as pool:
        list(pool.map(game, jobs))


def validate(rows, pair, seed):
    if [r["seat"] for r in rows] != [0, 1] or any(
        r["pair"] != pair
        or r["seed"] != seed
        or r["probe"] != 0
        or r["error"]
        or r["winner"] not in (0, 1)
        for r in rows
    ):
        raise ValueError(f"invalid or incomplete deal {seed}")


def collect(root, folders):
    decks = {}
    seen = set()
    for folder in folders:
        manifest = read(root / folder / "manifest.json")
        for f, h in manifest["hashes"].items():
            p = root / Path(f).name
            if p.suffix == ".json" and digest(p) != h:
                raise ValueError(f"changed input {p.name}")
        for name, pair, seed in manifest["jobs"]:
            if seed in seen:
                raise ValueError("deal was counted twice")
            seen.add(seed)
            if name not in decks:
                decks[name] = read(root / name)["decks"]
            ds = [decks[name][i] for i in pair]
            if ds[0]["format"] != ds[1]["format"] or any(
                d["split"] != "test" for d in ds
            ):
                raise ValueError("expected matched test decks")
            rows = list(
                map(
                    json.loads,
                    (root / folder / f"{seed}.jsonl").read_text().splitlines(),
                )
            )
            validate(rows, pair, seed)
            for seat, r in enumerate(rows):
                i = seat ^ (seed & 1)
                events = r["events"][seat]
                yield dict(
                    trial=folder,
                    model=manifest["model"],
                    seed=seed,
                    seat=seat,
                    format=ds[i]["format"],
                    deck=ds[i]["name"],
                    opponent=ds[1 - i]["name"],
                    deck_id=ds[i]["id"],
                    opponent_id=ds[1 - i]["id"],
                    turns=r["turn"],
                    won=int(r["winner"] == seat),
                    changed=events.get("academy_change", 0),
                    waited=events.get("academy_wait", 0),
                    retained=events.get("academy_keep", 0),
                )


def paired(rows):
    by = defaultdict(list)
    for r in rows:
        by[r["seed"]].append(r)
    groups = defaultdict(list)
    swings = Counter()
    for pair in by.values():
        a, b = pair
        if (
            (a["seat"], b["seat"]) != (0, 1)
            or a["deck_id"] != b["opponent_id"]
            or a["opponent_id"] != b["deck_id"]
        ):
            raise ValueError("unmatched seat assignments")
        wins = a["won"] + b["won"]
        swings[wins] += 1
        groups[tuple(sorted([a["deck_id"], a["opponent_id"]]))].append(wins)
    # Resample whole matchups, keeping both seats and every repeat together.
    rng = random.Random(120)
    pool = [(sum(v), 2 * len(v)) for v in groups.values()]
    dist = []
    for _ in range(10000):
        v = rng.choices(pool, k=len(pool))
        dist.append(sum(a for a, b in v) / sum(b for a, b in v))
    dist.sort()
    return dict(
        games=len(rows),
        wins=sum(r["won"] for r in rows),
        sweeps=swings[2],
        splits=swings[1],
        swept=swings[0],
        matchups=len(groups),
        interval=[dist[249], dist[9749]] if dist[0] != dist[-1] else None,
        interventions=sum(bool(r["changed"] or r["waited"]) for r in rows),
    )


def tactical(root):
    base = None
    out = {}
    for stage in range(115, 121):
        cases = list(
            map(json.loads, (root / f"test{stage}.jsonl").read_text().splitlines())
        )
        if not cases or len(set(x["seed"] for x in cases)) != len(cases):
            raise ValueError("missing or repeated test cases")
        if base is None:
            base = cases
        stats = defaultdict(Counter)
        for a, b in zip(cases, base, strict=True):
            if (a["seed"], a["family"]) != (b["seed"], b["family"]):
                raise ValueError("misaligned case")
            for k in ("all", a["family"]):
                stats[k].update(
                    n=1,
                    wins=a["win"],
                    gained=a["win"] and not b["win"],
                    lost=b["win"] and not a["win"],
                    improved=a["score"] > b["score"],
                    worse=a["score"] < b["score"],
                )
        out[stage] = dict(stats)
    return out


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("root", type=Path)
    p.add_argument("groups", nargs="*")
    p.add_argument("--binary", type=Path)
    p.add_argument("--workers", type=int, default=2)
    args = p.parse_args()
    if args.binary:
        for group in args.groups:
            schedule = read(args.root / "schedule.json")
            run(
                args.binary,
                args.root / "v115.json",
                args.root / "v120.json",
                args.root,
                schedule[group],
                args.root / group,
                args.workers,
            )
    print(
        json.dumps(
            (
                paired(list(collect(args.root, args.groups)))
                if args.groups
                else tactical(args.root)
            ),
            indent=2,
        )
    )
