"""Branch full games at one decision. Reuse a native worker per deck pair."""

import argparse
from collections import defaultdict
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
from pathlib import Path
import random
import select
import subprocess
from threading import Lock
import time
from run_catalog import matchups


def fork_indices(menus, limit, seed):
    # Rotate through kinds and seats, independent of which seat won.
    buckets = defaultdict(list)
    rng = random.Random(seed ^ 0x25A)
    for i, m in enumerate(menus, 1):
        buckets[m["kind"], m["p"]].append(i)
    order = list(buckets)
    rng.shuffle(order)
    for queue in buckets.values():
        rng.shuffle(queue)
    picks = []
    while len(picks) < min(limit, len(menus)):
        for key in order:
            if buckets[key]:
                picks.append(buckets[key].pop())
                if len(picks) == limit:
                    break
    return sorted(picks, reverse=True)


def verify(base, branch, probe):
    if branch["error"]:
        return branch["error"]
    if base["discarded_plans"] or branch["discarded_plans"]:
        return "payment replay changed initial conditions"
    if len(branch["menus"]) < probe:
        return "missed fork"
    if branch["menus"][: probe - 1] != base["menus"][: probe - 1]:
        return "prefix mismatch"
    expected = dict(base["menus"][probe - 1], alt=True)
    if branch["menus"][probe - 1] != expected:
        return "fork mismatch"
    if any(m["alt"] for m in branch["menus"][probe:]):
        return "multiple interventions"
    return None


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def schedule(manifest, train, offset, pairs, deals):
    counts = defaultdict(int)
    jobs = []
    for i, pair in matchups(manifest, "train" if train else "test", offset):
        fmt = manifest["decks"][pair[0]]["format"]
        if counts[fmt] >= pairs:
            continue
        counts[fmt] += 1
        seeds = [25000000 + offset * 100000 + i * 100 + j for j in range(deals)]
        jobs.append((fmt, pair, seeds))
    if (
        len(counts) != 8
        or min(counts.values()) < pairs
        or not (0 < deals <= 100 and 0 < pairs)
    ):
        raise ValueError("expected requested number of matchups in eight formats")
    jobs.sort(
        key=lambda j: (
            j[0] != "commander",
            j[0] != "paupercommander",
            j[0] != "standard",
        )
    )
    return jobs


def run(args):
    train = args.mode == "impact"
    if train and args.baseline != args.candidate:
        raise ValueError("self-play requires identical policies")
    jobs = schedule(
        json.loads(args.manifest.read_text()),
        train,
        args.offset,
        args.pairs,
        args.deals,
    )
    if args.formats:
        if not train or set(args.formats) - {fmt for fmt, _, _ in jobs}:
            raise ValueError("only known training formats can be sharded")
        jobs = [job for job in jobs if job[0] in args.formats]
    if args.skip_pairs:
        skip = set(
            tuple(pair)
            for _, pair, _ in schedule(
                json.loads(args.manifest.read_text()),
                train,
                args.offset,
                args.skip_pairs,
                args.deals,
            )
        )
        jobs = [job for job in jobs if tuple(job[1]) not in skip]
    if args.mirrors:
        if not train:
            raise ValueError("mirrors are training only")
        jobs = [(fmt, [pair[0], pair[0]], seeds) for fmt, pair, seeds in jobs]
    if not jobs:
        raise ValueError("empty schedule")
    meta = {
        name: digest(getattr(args, name))
        for name in ("binary", "baseline", "candidate", "manifest")
    }
    lock = Lock()
    with args.output.open("x") as output:

        def worker(job):
            fmt, pair, seeds = job
            cmd = [
                str(args.binary.resolve()),
                args.mode,
                str(args.manifest),
                *map(str, pair),
                str(args.baseline),
                str(args.candidate),
            ]
            proc = None

            def close():
                nonlocal proc
                if proc:
                    proc.stdin.close()
                    if proc.poll() is None:
                        proc.terminate()
                    proc.wait()
                    proc.stdout.close()
                    proc = None

            def game(seed, seat, probe=0):
                nonlocal proc
                if proc is None:
                    proc = subprocess.Popen(
                        cmd, text=True, stdin=subprocess.PIPE, stdout=subprocess.PIPE
                    )
                start = time.monotonic()
                key = dict(
                    pair=pair,
                    format=fmt,
                    seed=seed,
                    seat=seat,
                    probe=probe,
                    mode=args.mode,
                )
                try:
                    proc.stdin.write(json.dumps([seed, seat, probe]) + "\n")
                    proc.stdin.flush()
                    if not select.select([proc.stdout], [], [], args.timeout)[0]:
                        raise TimeoutError("game timeout")
                    line = proc.stdout.readline()
                    if not line:
                        raise RuntimeError(f"worker exit {proc.wait()}")
                    r = json.loads(line)
                    if any(r[k] != key[k] for k in ("pair", "seed", "seat", "probe")):
                        raise RuntimeError("wrong worker result")
                except (TimeoutError, RuntimeError, ValueError, BrokenPipeError) as e:
                    close()
                    r = dict(error=str(e))
                return dict(r, **key, seconds=round(time.monotonic() - start, 3))

            try:
                for seed in seeds:
                    if train:
                        base = game(seed, 2)
                        branches = []
                        if not base["error"]:
                            for probe in fork_indices(base["menus"], args.limit, seed):
                                r = game(seed, 2, probe)
                                r["error"] = verify(base, r, probe)
                                branches.append(
                                    {
                                        k: r.get(k)
                                        for k in (
                                            "probe",
                                            "error",
                                            "turn",
                                            "winner",
                                            "seconds",
                                        )
                                    }
                                )
                        base.update(branches=branches)
                        rows = [base]
                    else:
                        rows = [game(seed, s) for s in (0, 1)]
                    with lock:
                        for r in rows:
                            r["hashes"] = meta
                            print(
                                json.dumps(r, separators=(",", ":")),
                                file=output,
                                flush=True,
                            )
                            if train:
                                valid = [b for b in r["branches"] if not b["error"]]
                                print(
                                    fmt,
                                    seed,
                                    len(r["branches"]),
                                    len(valid),
                                    sum(b["winner"] != r["winner"] for b in valid),
                                    r["error"] or "",
                                    flush=True,
                                )
                            else:
                                print(
                                    fmt,
                                    seed,
                                    r["seat"],
                                    r.get("winner"),
                                    r["error"] or "",
                                    flush=True,
                                )
            finally:
                close()

        with ThreadPoolExecutor(args.workers) as pool:
            list(pool.map(worker, jobs))


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("mode", choices=["impact", "tournament"])
    for name in ("binary", "manifest", "baseline", "candidate", "output"):
        p.add_argument(name, type=Path)
    p.add_argument("--formats", nargs="+", help="training formats for this worker pool")
    p.add_argument("--mirrors", action="store_true")
    p.add_argument("--skip-pairs", type=int, default=0)
    for k, v in dict(
        workers=5, offset=0, pairs=2, deals=4, limit=8, timeout=180
    ).items():
        p.add_argument("--" + k, type=int, default=v)
    run(p.parse_args())
