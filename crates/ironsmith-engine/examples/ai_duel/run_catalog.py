"""One worker per deck pair, with per-game timeouts and explicit failure records."""

import argparse
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import random
import select
import subprocess
import threading


def matchups(data, split, offset):
    formats = sorted(
        {d["format"] for d in data["decks"]},
        key=lambda f: (f in ("commander", "paupercommander"), f),
    )
    pair_id = 0
    for fmt in formats:
        indices = [
            k
            for k, d in enumerate(data["decks"])
            if d["format"] == fmt and d["split"] == split
        ]
        if not indices or len(indices) % 4:
            raise ValueError(f"{fmt}: expected complete groups of four {split} decks")
        order = [(0, 1, 2, 3), (0, 2, 1, 3), (0, 3, 1, 2)][offset % 3]
        for start in range(0, len(indices), 4):
            for k in (0, 2):
                yield pair_id, [
                    indices[start + order[k]],
                    indices[start + order[k + 1]],
                ]
                pair_id += 1


def interventions(game, limit):
    if game["error"]:
        return []
    # Sample one per family first, then fill remaining slots without replacement.
    rng = random.Random(game["seed"])
    indices = list(range(len(game["menus"])))
    rng.shuffle(indices)
    if game.get("strategy"):
        # Give contested spell order and attack declarations first pick.
        def tier(i):
            m = game["menus"][i]
            if m["kind"] == "attack":
                return 1
            x, y = m["rows"]
            return 0 if x[10] and y[10] else 2 if x[9] else 3

        indices.sort(key=tier)
    picks, rest, seen = [], [], set()
    for i in indices:
        kind = game["menus"][i]["kind"]
        (rest if kind in seen else picks).append(i + 1)
        seen.add(kind)
    return (picks + rest)[:limit]


def retry_jobs(path, jobs, seed_for, stream, mode, probes):
    """Replay every branch/seat of a failed deal. Never mix two attempts."""
    groups = {}
    with open(path) as source:
        for line in source:
            row = json.loads(line)
            groups.setdefault(row["seed"], []).append(row)
    pending = []
    for n, pair, indices in jobs:
        retry = []
        for i in indices:
            seed = seed_for(n, i)
            rows = groups.pop(seed, [])
            if any(r["pair"] != pair for r in rows):
                raise ValueError("pair mismatch")
            wanted = (
                [(0, 0), (1, 0)]
                if mode in ("arena", "search-arena", "search-deep")
                else [(2, 0)]
            )
            if mode in ("train", "strategy") and rows:
                wanted.extend((2, p) for p in interventions(rows[0], probes))
            if (
                any(r["error"] for r in rows)
                or [(r["seat"], r["probe"]) for r in rows] != wanted
            ):
                retry.append(i)
            else:
                for row in rows:
                    stream.write(json.dumps(row, separators=(",", ":")) + "\n")
        if retry:
            pending.append((n, pair, retry))
    if groups:
        raise ValueError("unexpected seed")
    return pending


def run(args):
    data = json.loads(Path(args.decks).read_text())
    lock = threading.Lock()
    test = args.mode not in ("train", "strategy", "coach")

    def seed_for(n, j):
        start = (
            14100000 if test else (15000000 if len(data["decks"]) > 48 else 14000000)
        )
        if args.mode == "strategy":
            start = 16000000
        if args.mode == "coach":
            start = 17000000
        return start + 10000 * args.offset + 100 * n + j

    with open(args.output, "x") as stream:

        def worker(job):
            n, pair, indices = job
            command = [
                args.binary,
                (
                    args.mode
                    if args.mode in ("coach", "search-arena", "search-deep")
                    else (
                        "strategy"
                        if args.mode in ("strategy", "evaluate-boards")
                        else "catalog"
                    )
                ),
                args.decks,
                *map(str, pair),
                args.baseline,
                args.candidate or args.baseline,
            ]
            proc = None

            def close():
                nonlocal proc
                if proc is not None:
                    proc.stdin.close()
                    if proc.poll() is None:
                        proc.terminate()
                    proc.wait()
                    proc.stdout.close()
                    proc = None

            def game(seed, seat=2, probe=0):
                nonlocal proc
                if proc is None:
                    proc = subprocess.Popen(
                        command,
                        stdin=subprocess.PIPE,
                        stdout=subprocess.PIPE,
                        text=True,
                    )
                try:
                    proc.stdin.write(json.dumps([seed, seat, probe]) + "\n")
                    proc.stdin.flush()
                    if not select.select([proc.stdout], [], [], args.timeout)[0]:
                        raise TimeoutError("wall-clock limit")
                    raw = proc.stdout.readline()
                    if not raw:
                        raise RuntimeError(f"worker exit {proc.wait()}")
                    result = json.loads(raw)
                    if (result["seed"], result["seat"], result["probe"]) != (
                        seed,
                        seat,
                        probe,
                    ):
                        raise ValueError("response out of order")
                except (BrokenPipeError, TimeoutError, RuntimeError) as error:
                    close()
                    result = dict(
                        pair=pair, seed=seed, seat=seat, probe=probe, error=str(error)
                    )
                with lock:
                    stream.write(json.dumps(result, separators=(",", ":")) + "\n")
                    stream.flush()
                return result

            try:
                for j in indices:
                    seed = seed_for(n, j)
                    if args.mode in ("arena", "search-arena", "search-deep"):
                        game(seed, 0)
                        game(seed, 1)
                    else:
                        base = game(seed)
                        if not test and args.mode != "coach":
                            for probe in interventions(base, args.probes):
                                game(seed, probe=probe)
            finally:
                close()
            print("finished", pair, flush=True)

        jobs = list(matchups(data, "test" if test else "train", args.offset))
        if args.mode in ("train", "strategy", "coach"):
            # Interleave formats so no single long matchup monopolizes the last workers.
            jobs.sort(key=lambda j: j[0] % 6)
        # Split arena work into short chunks so a long control matchup
        # doesn't serialize the run. Keep both seats in the same worker.
        if args.mode in ("arena", "search-arena", "search-deep"):
            # Queue control and large singleton matchups first.
            jobs.sort(
                key=lambda job: data["decks"][job[1][0]]["format"]
                not in ("pioneer", "commander", "paupercommander")
            )
            jobs = [
                (n, pair, range(i, min(i + 3, args.deals)))
                for i in range(0, args.deals, 3)
                for n, pair in jobs
            ]
        else:
            jobs = [(n, pair, range(args.deals)) for n, pair in jobs]
        if args.retry_from:
            jobs = retry_jobs(
                args.retry_from, jobs, seed_for, stream, args.mode, args.probes
            )
        with ThreadPoolExecutor(max_workers=args.workers) as executor:
            list(executor.map(worker, jobs))


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument(
        "mode",
        choices=[
            "search-deep",
            "search-arena",
            "coach",
            "train",
            "strategy",
            "baseline",
            "evaluate-boards",
            "arena",
        ],
    )
    for name in ("binary", "decks", "baseline", "output"):
        p.add_argument(name)
    p.add_argument("--candidate")
    p.add_argument("--retry-from")
    for key, default in [
        ("workers", 3),
        ("deals", 6),
        ("probes", 4),
        ("offset", 0),
        ("timeout", 90),
    ]:
        p.add_argument("--" + key, type=int, default=default)
    args = p.parse_args()
    if (args.mode in ("arena", "search-arena", "search-deep")) != bool(args.candidate):
        p.error("only arena requires a candidate")
    run(args)
