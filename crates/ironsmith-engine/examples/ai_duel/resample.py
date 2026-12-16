"""Offline sampled futures for decisive v25 training forks and neutral controls."""

from concurrent.futures import ThreadPoolExecutor
from collections import defaultdict
from pathlib import Path
import argparse
import json
import random
import subprocess
import time

from outcome_games import digest


def select(rows):
    jobs = []
    controls = defaultdict(list)
    seen = set()
    for r in sorted(rows, key=lambda r: r["seed"]):
        group = tuple(sorted(r["pair"]))
        if (group, r["seed"]) in seen:
            raise ValueError("duplicate self-play game")
        seen.add((group, r["seed"]))
        if r["mode"] != "impact" or r["seat"] != 2 or r["probe"] != 0:
            raise ValueError("expected training game")
        if r["error"] or r["discarded_plans"]:
            continue
        decisive = []
        for b in r["branches"]:
            if b["error"]:
                continue
            m = r["menus"][b["probe"] - 1]
            job = (r, b)
            if b["winner"] != r["winner"]:
                decisive.append(job)
            elif m["kind"] in ("spell", "attack", "block"):
                controls[group].append(job)
        # Select uniformly within the deal. Reversals going either way count.
        if decisive:
            jobs.append(random.Random(26000 + r["seed"]).choice(decisive))
    rng = random.Random(26012)
    for pair, options in sorted(controls.items()):
        jobs.append(rng.choice(options))
    return sorted(
        jobs, key=lambda j: j[0]["seconds"] + 6 * j[1]["seconds"], reverse=True
    )


def run(args):
    hashes = {k: digest(getattr(args, k)) for k in ("manifest", "binary", "base")}
    meta = json.loads(args.manifest.read_bytes())
    roots = []
    for file in args.paths:
        with file.open() as f:
            for r in map(json.loads, f):
                h = r["hashes"]
                if (
                    h["manifest"] != hashes["manifest"]
                    or h["baseline"] != hashes["base"]
                    or h["candidate"] != h["baseline"]
                ):
                    raise ValueError("mismatched source")
                if any(
                    i < 0
                    or meta["decks"][i]["split"] != "train"
                    or meta["decks"][i]["format"] != r["format"]
                    for i in r["pair"]
                ):
                    raise ValueError("training decks only")
                roots.append(r)
    jobs = select(roots)
    print(len(jobs), "forks", flush=True)

    def worker(job):
        r, b = job
        m = r["menus"][b["probe"] - 1]
        cmd = [
            args.binary.resolve(),
            "belief",
            args.manifest,
            *map(str, r["pair"]),
            args.base,
            args.base,
        ]
        req = [r["seed"], b["probe"], m["turn"], args.worlds]
        begin = time.monotonic()
        out = dict(
            seed=r["seed"],
            probe=b["probe"],
            pair=r["pair"],
            format=r["format"],
            hashes=hashes,
            original=[r["winner"], b["winner"]],
            worlds=[],
            menu=m,
        )
        try:
            proc = subprocess.run(
                cmd,
                text=True,
                input=json.dumps(req) + "\n",
                capture_output=True,
                timeout=args.timeout,
                check=True,
            )
            response = json.loads(proc.stdout)
            if any(response[k] != out[k] for k in ["seed", "pair", "probe"]):
                raise ValueError("worker mismatch")
            if response["error"]:
                raise ValueError(response["error"])
            if response["menu"] != m:
                raise ValueError("original observation mismatch")
            if len(response["worlds"]) != args.worlds:
                raise ValueError("partial worlds")
            out.update(worlds=response["worlds"], error=None)
        except (subprocess.SubprocessError, ValueError) as e:
            out.update(error=str(e))
        out["seconds"] = round(time.monotonic() - begin, 3)
        return out

    from concurrent.futures import as_completed

    with args.output.open("x") as stream, ThreadPoolExecutor(args.workers) as pool:
        for future in as_completed([pool.submit(worker, j) for j in jobs]):
            r = future.result()
            print(json.dumps(r, separators=(",", ":")), file=stream, flush=True)
            print(
                r["format"],
                r["seed"],
                r["probe"],
                sum(not w["error"] for w in r["worlds"]),
                r["error"] or "",
                flush=True,
            )


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    for k in ("binary", "manifest", "base", "output"):
        p.add_argument(k, type=Path)
    p.add_argument("paths", nargs="+", type=Path)
    p.add_argument("--worlds", type=int, default=3, choices=range(1, 13))
    p.add_argument("--workers", type=int, default=5)
    p.add_argument("--timeout", type=int, default=360)
    run(p.parse_args())
