"""Stream v115-only trajectories to the card JEPA shards without any forks."""

import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor, as_completed
import json
from pathlib import Path
import subprocess
import time

import numpy as np

from jepa_active import frame
from jepa_card_data import Pack
from jepa_deltas import jobs, check_game
from jepa_features import digest
from jepa_worlds import manifest

MODE = "bulk-policy-full125"


def settings(root, batch):
    if not 1 <= batch < 16:
        raise ValueError("batch zero reserved for uniform pairs")
    return dict(
        mode=MODE,
        batch=batch,
        actor=digest(root / "actor-bulk"),
        files={k: digest(k) for k in ("train.json", "v115.json", "names.json")},
        sources={
            k: digest(Path(__file__).with_name(k))
            for k in (
                "jepa_bulk.py",
                "jepa_card_data.py",
                "jepa_deltas.py",
                "jepa_boundaries.py",
            )
        },
        plan=jobs(batch),
    )


def game(g, blobs, job, seed):
    # Only in memory, bridge to the original packer so schema, validation
    # and same-seat target alignment are shared by all trajectories.
    g["branches"] = []
    if "winner" in g["end"]:
        for row in g["rows"]:
            if "truth" in row:
                raise ValueError("privileged inputs")
            raw = blobs[row["x"]]
            if not 0 <= row["base"] < raw[4]:
                raise ValueError("invalid teacher action")
            row["x"] = raw.hex()
        g["turns"] = [
            dict(turn=t, x=[blobs[i].hex() for i in v]) for t, v in g["turns"]
        ]
    else:
        g.update(rows=[], turns=[])
    check_game(g, job, seed)
    return g


def play(actor, job):
    cmd = [actor, MODE, "train.json", *map(str, job["pair"]), "v115.json", "names.json"]
    with subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
        proc.stdin.write("".join(f"{s}\n" for s in job["seeds"]).encode())
        proc.stdin.close()
        games = [game(*frame(proc.stdout), job, s) for s in job["seeds"]]
        if proc.stdout.read(1) or proc.wait():
            raise ValueError("bulk collector failed")
    return games


def collect(root, batch, workers, limit=0):
    folder = root / f"bulk-data-{batch}"
    cfg = settings(root, batch)
    manifest(folder, cfg)
    plan = cfg["plan"]
    if len(plan) % 8 or not 0 <= limit <= len(plan) // 8:
        raise ValueError("invalid shard count")
    key = digest(folder / "settings.json")

    def shard(j):
        path = folder / f"{j:03}.npz"
        if not path.exists():
            pack = Pack()
            for job in plan[8 * j : 8 * j + 8]:
                for g in play(root / "actor-bulk", job):
                    pack.counts["games"] += 1
                    pack.counts["errors"] += int("error" in g["end"])
                    pack.game(g, job["fold"])
            if not pack.states:
                raise ValueError("empty shard")
            pack.write(path, [key, str(j)])
        with np.load(path, allow_pickle=False) as d:
            meta = json.loads(str(d["meta"]))
            if (
                meta["hashes"] != [key, str(j)]
                or meta["counts"].get("pairs", 0)
                or meta["counts"]["games"] != 32
            ):
                raise ValueError("wrong bulk source")
            return digest(path), meta["counts"], d["ids"]

    n = limit or len(plan) // 8
    with ThreadPoolExecutor(workers) as pool:
        pending = {pool.submit(shard, j): j for j in range(n)}
        counts = Counter()
        shards = [None] * n
        ids = []
        start = time.monotonic()
        for f in as_completed(pending):
            sha, codes, hashes = f.result()
            counts.update(codes)
            ids.append(hashes)
            shards[pending[f]] = sha
            print(
                len(ids),
                n,
                round(time.monotonic() - start, 2),
                dict(counts),
                flush=True,
            )
    counts["distinct"] = len(np.unique(np.concatenate(ids)))
    report = dict(settings=key, shards=shards, counts=counts)
    name = f"prefix-{n}.json" if limit else "result.json"
    (folder / name).write_text(json.dumps(report, indent=2) + "\n")
    print(dict(counts), flush=True)


def verified(root, batch, limit=0):
    folder = root / f"bulk-data-{batch}"
    cfg = settings(root, batch)
    if cfg != json.loads((folder / "settings.json").read_text()):
        raise ValueError("wrong bulk schedule")
    report = json.loads(
        (folder / (f"prefix-{limit}.json" if limit else "result.json")).read_text()
    )
    if report["settings"] != digest(folder / "settings.json") or len(
        report["shards"]
    ) != (limit or len(cfg["plan"]) // 8):
        raise ValueError("wrong bulk report")
    result = []
    for j, sha in enumerate(report["shards"]):
        path = folder / f"{j:03}.npz"
        if digest(path) != sha:
            raise ValueError("changed bulk data")
        result.append((path, sha))
    return result


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("--batch", type=int, required=True)
    p.add_argument("--limit", type=int, default=0)
    p.add_argument("--workers", type=int, default=2)
    collect(**vars(p.parse_args()))
