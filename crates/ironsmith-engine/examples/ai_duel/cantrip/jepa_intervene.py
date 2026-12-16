"""Offline interventions on train-only v115 deals, followed to terminal outcomes."""

import argparse
from collections import defaultdict
from concurrent.futures import ThreadPoolExecutor
import gzip
import json
import os
from pathlib import Path
import random

from evaluate import decks
from jepa_features import CAST, PASS, digest, unpack
from search import Host
from volume import draws

MODE = "serve-policy-full125"


def alternatives(row):
    """Restrict changes to single combat choices, spell selection and targets."""
    base = row["base"]
    ask = row["ask"]
    if ask not in ("Priority", "DeclareAttackers", "DeclareBlockers", "ChooseTarget"):
        return []
    x = bytes.fromhex(row["x"])
    if "truth" in row or x[0] != 4 or x[5] or not 0 <= base < x[4]:
        raise ValueError("invalid root")
    moves = [i for i in range(x[4]) if i != base]
    if ask != "Priority":
        return moves
    data = unpack([x])
    cats = data["cats"][0, data["legal"][0]]
    if cats[base, 7] != PASS and cats[base, 8] != CAST:
        return []
    return [i for i in moves if cats[i, 8] == CAST]


def trace(host, seed, reference=None, index=None, move=None):
    """Use a fresh start for every line. Never branch on a live player's deal."""
    row = host.ask("start", seed, 2)
    rows = []
    while "x" in row:
        i = len(rows)
        if i >= 1800:
            return rows, dict(error="prompt cap")
        pick = row["base"]
        if reference is not None and i <= index:
            if any(
                row[k] != reference[i][k] for k in ("actor", "turn", "ask", "base", "x")
            ):
                raise ValueError("teacher prefix diverged")
            if i == index:
                if move not in alternatives(row):
                    raise ValueError("invalid intervention")
                pick = move
        rows.append({k: row[k] for k in ("x", "actor", "turn", "ask", "base")})
        row = host.ask("play" if i else "finish", pick)
    if "error" not in row:
        if row["winner"] not in (None, 0, 1) or (
            index is not None and len(rows) <= index
        ):
            raise ValueError("invalid terminal")
    return rows, row


def select(rows, seed, limit):
    # Round robin over prompt families, independent of game result.
    rng = random.Random(seed ^ 3207)
    groups = defaultdict(list)
    for i, r in enumerate(rows):
        if r["turn"] < 2:
            continue
        options = alternatives(r)
        if options:
            groups[r["ask"]].append((i, rng.choice(options)))
    for items in groups.values():
        rng.shuffle(items)
    chosen = []
    while len(chosen) < limit:
        keys = [k for k in groups if groups[k]]
        if not keys:
            break
        rng.shuffle(keys)
        for k in keys:
            chosen.append(groups[k].pop())
            if len(chosen) == limit:
                break
    return chosen


def later(rows, i):
    r = rows[i]
    return next(
        (
            q["x"]
            for q in rows[i + 1 :]
            if q["actor"] == r["actor"] and q["turn"] > r["turn"]
        ),
        None,
    )


def game(host, seed, limit):
    ref, end = trace(host, seed)
    result = dict(seed=seed, teacher=end, rows=[])
    if "error" in end:
        return result
    for i, alt in select(ref, seed, limit):
        line, stop = trace(host, seed, ref, i, alt)
        result["rows"].append(
            dict(
                **ref[i], i=i, alt=alt, end=stop, after=[later(ref, i), later(line, i)]
            )
        )
        if stop.get("error") == "prompt cap":
            break
    return result


def collect(out, count, seed, per_game, workers, tail=0):
    panel = draws()
    if any(decks("train.json")[j]["split"] != "train" for pair in panel for j in pair):
        raise ValueError("non-training deck")
    out.mkdir(parents=True, exist_ok=True)
    cfg = dict(
        mode=MODE,
        count=count,
        seed=seed,
        per_game=per_game,
        checksums={
            f: digest(f) for f in ("train.json", "actor", "names.json", "v115.json")
        },
    )
    manifest = out / "settings.json"
    if manifest.exists() and json.loads(manifest.read_text()) != cfg:
        raise ValueError("different collection")
    if not manifest.exists():
        manifest.write_text(json.dumps(cfg, indent=2))
    if not 0 <= tail <= count:
        raise ValueError("bad shard size")

    def worker(i):
        path = out / f"{i:04}.json.gz"
        if path.exists():
            return
        pair = panel[i % len(panel)]
        h = Host("train.json", pair, "115", MODE)
        try:
            d = game(h, seed + 101 * i, per_game)
        finally:
            h.close()
        d["pair"] = pair
        temp = path.with_suffix(f".{os.getpid()}.tmp")
        with gzip.open(temp, "wt", compresslevel=2) as f:
            json.dump(d, f)
        if path.exists():
            with gzip.open(path) as f:
                if json.load(f) != dict(d, pair=list(pair)):
                    raise ValueError("inconsistent replay")
            temp.unlink()
        else:
            temp.replace(path)
        print(
            i,
            len(d["rows"]),
            d["teacher"].get("error"),
            sum("error" in r["end"] for r in d["rows"]),
            flush=True,
        )

    with ThreadPoolExecutor(workers) as pool:
        jobs = range(count - 1, count - tail - 1, -1) if tail else range(count)
        list(pool.map(worker, jobs))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("out", type=Path)
    p.add_argument("--count", type=int, default=96)
    p.add_argument("--per-game", type=int, default=8)
    p.add_argument("--seed", type=int, default=131000000)
    p.add_argument("--workers", type=int, default=6)
    p.add_argument(
        "--tail",
        type=int,
        default=0,
        help="process just the last N deals in reverse order",
    )
    collect(**vars(p.parse_args()))
