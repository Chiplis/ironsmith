"""Measure CPU for native two-seat runs under contention, one process at a time."""

import argparse
import json
from pathlib import Path
import resource
import subprocess
import time
from run_catalog import matchups


def cpu():
    r = resource.getrusage(resource.RUSAGE_CHILDREN)
    return r.ru_utime + r.ru_stime


def measure(binary, manifest, weights, pair, seed):
    # One complete process includes compiler setup. Both sides play the same
    # policy. Different policies can reach different states and game lengths.
    t0, c0 = time.monotonic(), cpu()
    result = subprocess.run(
        [
            str(binary),
            "catalog",
            str(manifest),
            *map(str, pair),
            str(weights),
            str(weights),
        ],
        input=json.dumps([seed, 2, 0]) + "\n",
        text=True,
        capture_output=True,
        check=True,
        timeout=400,
    )
    seconds, wall = cpu() - c0, time.monotonic() - t0
    row = json.loads(result.stdout)
    if row["error"] or row["seed"] != seed or row["pair"] != pair or row["seat"] != 2:
        raise ValueError(row.get("error") or "unexpected response")
    return dict(
        policy=weights.stem,
        seed=seed,
        pair=pair,
        turns=row["turn"],
        cpu_seconds=seconds,
        wall_seconds=wall,
        priority_prompts=sum(m.get("priority", [0])[0] for m in row["categories"]),
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for k in ("binary", "manifest", "base", "candidate"):
        parser.add_argument(k, type=Path)
    args = parser.parse_args()
    data = json.loads(args.manifest.read_text())
    seen = set()
    for i, pair in matchups(data, "test", 0):
        fmt = data["decks"][pair[0]]["format"]
        if fmt in seen:
            continue
        seen.add(fmt)
        order = [args.base, args.candidate]
        if len(seen) % 2:
            order.reverse()
        for m in order:
            print(
                json.dumps(
                    dict(
                        format=fmt,
                        **measure(args.binary, args.manifest, m, pair, 18100000 + i)
                    )
                ),
                flush=True,
            )
