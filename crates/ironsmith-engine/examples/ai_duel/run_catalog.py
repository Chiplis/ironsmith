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
    formats = sorted({d["format"] for d in data["decks"]})
    for i, fmt in enumerate(formats):
        indices = [
            k
            for k, d in enumerate(data["decks"])
            if d["format"] == fmt and d["split"] == split
        ]
        if len(indices) != 4:
            raise ValueError(f"{fmt}: expected four {split} decks")
        order = [(0, 1, 2, 3), (0, 2, 1, 3), (0, 3, 1, 2)][offset % 3]
        for k in (0, 2):
            yield i * 2 + k // 2, [indices[order[k]], indices[order[k + 1]]]


def interventions(game, limit):
    if game["error"]:
        return []
    # Sample one per family first, then fill remaining slots without replacement.
    rng = random.Random(game["seed"])
    indices = list(range(len(game["menus"])))
    rng.shuffle(indices)
    picks, rest, seen = [], [], set()
    for i in indices:
        kind = game["menus"][i]["kind"]
        (rest if kind in seen else picks).append(i + 1)
        seen.add(kind)
    return (picks + rest)[:limit]


def run(args):
    data = json.loads(Path(args.decks).read_text())
    lock = threading.Lock()
    test = args.mode != "train"
    with open(args.output, "x") as stream:

        def worker(job):
            n, pair, indices = job
            command = [
                args.binary,
                "catalog",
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
                    seed = (
                        (14100000 if test else 14000000)
                        + 10000 * args.offset
                        + 100 * n
                        + j
                    )
                    if args.mode == "arena":
                        game(seed, 0)
                        game(seed, 1)
                    else:
                        base = game(seed)
                        if not test:
                            for probe in interventions(base, args.probes):
                                game(seed, probe=probe)
            finally:
                close()
            print("finished", pair, flush=True)

        jobs = list(matchups(data, "test" if test else "train", args.offset))
        # Split arena work into short chunks so a long control matchup
        # doesn't serialize the run. Keep both seats in the same worker.
        if args.mode == "arena":
            jobs.sort(key=lambda job: data["decks"][job[1][0]]["format"] != "pioneer")
            jobs = [
                (n, pair, range(i, min(i + 3, args.deals)))
                for i in range(0, args.deals, 3)
                for n, pair in jobs
            ]
        else:
            jobs = [(n, pair, range(args.deals)) for n, pair in jobs]
        with ThreadPoolExecutor(max_workers=args.workers) as executor:
            list(executor.map(worker, jobs))


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("mode", choices=["train", "baseline", "arena"])
    for name in ("binary", "decks", "baseline", "output"):
        p.add_argument(name)
    p.add_argument("--candidate")
    for key, default in [
        ("workers", 3),
        ("deals", 6),
        ("probes", 4),
        ("offset", 0),
        ("timeout", 25),
    ]:
        p.add_argument("--" + key, type=int, default=default)
    args = p.parse_args()
    if (args.mode == "arena") != bool(args.candidate):
        p.error("only arena requires a candidate")
    run(args)
