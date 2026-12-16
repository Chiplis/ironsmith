"""Local paired-seat experiments. Train and test manifests stay separate."""

import argparse
import collections
import concurrent.futures
import json
from pathlib import Path
import subprocess
import time
from run_catalog import matchups


def run(args):
    manifest = json.loads(args.decks.read_text())
    train = args.mode != "tournament"
    jobs = []
    counts = collections.Counter()
    for i, pair in matchups(manifest, "train" if train else "test", args.round):
        fmt = manifest["decks"][pair[0]]["format"]
        if counts[fmt] >= args.pairs:
            continue
        counts[fmt] += 1
        for j in range(args.deals):
            seed = 24000000 + 100000 * args.round + i * 100 + j
            for seat in [0] if train else [0, 1]:
                jobs.append((pair, seed, seat, fmt))
    if not jobs:
        raise ValueError("empty run")

    def game(job):
        pair, seed, seat, fmt = job
        cmd = [
            str(args.binary.resolve()),
            args.mode,
            str(args.decks),
            *map(str, pair),
            str(args.baseline),
            str(args.candidate),
        ]
        start = time.monotonic()
        try:
            p = subprocess.run(
                cmd,
                text=True,
                capture_output=True,
                timeout=args.timeout,
                input=json.dumps([seed, seat, 0]) + "\n",
            )
            if p.returncode:
                raise RuntimeError(p.stderr[-600:] or f"exit {p.returncode}")
            row = json.loads(p.stdout)
            if (row["pair"], row["seed"], row["seat"]) != (pair, seed, seat):
                raise ValueError("worker returned a different deal")
        except (subprocess.TimeoutExpired, RuntimeError, ValueError) as err:
            row = dict(pair=pair, seed=seed, seat=seat, error=str(err))
        row.update(
            format=fmt, seconds=round(time.monotonic() - start, 3), mode=args.mode
        )
        return row

    with args.output.open("x") as f, concurrent.futures.ThreadPoolExecutor(
        args.workers
    ) as pool:
        futures = [pool.submit(game, j) for j in jobs]
        for n, task in enumerate(concurrent.futures.as_completed(futures), 1):
            r = task.result()
            print(json.dumps(r, separators=(",", ":")), file=f, flush=True)
            print(
                n,
                len(jobs),
                r["format"],
                r["seed"],
                r["seat"],
                r.get("winner"),
                r["seconds"],
                len(r.get("choices", [])),
                r["error"] or "",
                flush=True,
            )


def read(paths, train):
    for path in paths:
        with path.open() as stream:
            for line in stream:
                row = json.loads(line)
                if row["mode"] not in (
                    ("positions", "positions-alt") if train else ("tournament",)
                ):
                    raise ValueError("wrong split")
                if not row["error"]:
                    yield row


def report(args):
    pairs = collections.defaultdict(dict)
    for r in read(args.files, False):
        key = (r["format"], tuple(r["pair"]), r["seed"])
        if r["seat"] in pairs[key]:
            raise ValueError("duplicate seat")
        pairs[key][r["seat"]] = (
            0.5 if r["winner"] is None else int(r["winner"] == r["seat"])
        )
    grouped = collections.defaultdict(list)
    for (fmt, _, _), seats in pairs.items():
        if seats.keys() == {0, 1}:
            grouped[fmt].append(sum(seats.values()))
    all_pairs = sum(grouped.values(), [])
    for fmt, points in sorted(grouped.items()) + [("total", all_pairs)]:
        print(fmt, sum(points), len(points) * 2, collections.Counter(points))
    print(
        "unpaired or failed games",
        sum(1 for p in args.files for _ in p.open()) - 2 * len(all_pairs),
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    commands = p.add_subparsers(required=True)
    for command in ("positions", "positions-alt", "tournament"):
        c = commands.add_parser(command)
        c.set_defaults(func=run, mode=command)
        for name in ("binary", "decks", "baseline", "candidate", "output"):
            c.add_argument(name, type=Path)
        for k, v in dict(workers=3, pairs=1, round=0, deals=1, timeout=180).items():
            c.add_argument("--" + k, type=int, default=v)
    c = commands.add_parser("report")
    c.add_argument("files", nargs="+", type=Path)
    c.set_defaults(func=report)
    args = p.parse_args()
    args.func(args)
