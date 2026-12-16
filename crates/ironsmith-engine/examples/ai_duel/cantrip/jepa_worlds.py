"""Check individual moves against v115 on paired, resampled hidden cards."""

from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
import argparse
import gzip
import hashlib
import os
import json
from pathlib import Path
import random
from jepa_advantage import points, records
from jepa_features import digest
from jepa_intervene import MODE, alternatives
from search import Host

UNSAMPLEABLE = {
    "face-down public zone",
    "unordered known library group",
    "public count mismatch",
    "revealed hand",
}


def fingerprint(row):
    if "truth" in row:
        raise ValueError("hidden labels")
    return hashlib.sha256(bytes.fromhex(row["x"])).hexdigest()


def check_root(ref, row):
    if "truth" in row or any(
        row.get(k) != ref[k] for k in ("actor", "turn", "x", "base", "ask")
    ):
        raise ValueError("decision changed")


def finish_pair(entry, actor):
    ends = entry["ends"]
    if len(ends) != 2 or any(
        sum(("winner" in e, "error" in e, e.get("censored") is True)) != 1 for e in ends
    ):
        raise ValueError("malformed continuation")
    if all("winner" in e for e in ends):
        a, b = [points(e["winner"], actor) for e in ends]
        entry["gain"] = b - a
    elif any("error" in e for e in ends):
        entry["failed"] = True


def compare(h, root, choice, *, count=5, horizon=10, stream=0, checkpoint=False):
    """Pair options within worlds. The seed depends on the acting seat's observation."""
    obs = fingerprint(root)
    if choice not in alternatives(root):
        raise ValueError("unsupported alternative")
    rng = random.Random(f"v115-worlds:{stream}:{obs}")
    attempts = []
    seen = set()
    accepted = 0
    for _ in range(count * 2):
        salt = rng.getrandbits(56)
        if salt in seen:
            raise ValueError("repeated salt")
        seen.add(salt)
        world = h.ask("world", salt, {})
        entry = dict(salt=salt)
        attempts.append(entry)
        if "error" in world:
            entry["rejected"] = world["error"]
            if world["error"] in UNSAMPLEABLE:
                break
            continue
        if (
            world.get("node", 0) <= 0
            or "truth" in world
            or any(world.get(k) != root[k] for k in ("actor", "turn", "x", "ask"))
        ):
            raise ValueError("invalid sampled root")
        if world["base"] != root["base"]:
            entry["rejected"] = "changed teacher"
            continue
        # Every continuation uses the same v115 teacher after the root.
        command = "roll_save" if checkpoint else "roll"
        entry["ends"] = [
            h.ask(command, m, world["node"], horizon) for m in (root["base"], choice)
        ]
        finish_pair(entry, root["actor"])
        accepted += 1
        if accepted >= count:
            break
    return attempts


def measure(attempts):
    stats = Counter()
    for a in attempts:
        if "gain" in a:
            g = a["gain"]
            stats["help" if g > 0 else "harm" if g < 0 else "same"] += 1
            stats["net"] += g
            stats["complete"] += 1
        elif "rejected" in a:
            stats["rejected"] += 1
        elif "failed" in a:
            stats["failed"] += 1
        else:
            stats["censored"] += 1
    return stats


def manifest(folder, cfg):
    folder.mkdir(exist_ok=True, parents=True)
    p = folder / "settings.json"
    if p.exists():
        if json.loads(p.read_text()) != cfg:
            raise ValueError("different experiment")
    else:
        p.write_text(json.dumps(cfg, indent=2))


def save(path, data):
    # Development runs can calculate the same forecast concurrently.
    tmp = path.with_suffix(f".{os.getpid()}.tmp")
    with gzip.open(tmp, "wt", compresslevel=2) as f:
        json.dump(data, f)
    tmp.replace(path)


def read(path):
    with gzip.open(path) as f:
        return json.load(f)


def selected(folder, supplement=False):
    rows, _ = records(folder)
    groups = defaultdict(list)
    for r in rows:
        groups[r["seed"]].append(r)
    chosen = []
    for seed, items in groups.items():
        changed = [r for r in items if r["gain"]]
        same = [r for r in items if not r["gain"]]
        if supplement:
            if not changed and same:
                chosen.append(random.Random(seed + 117).choice(same))
        elif changed:
            chosen.extend(changed)
            if same:
                chosen.append(random.Random(seed + 117).choice(same))
    return chosen


def collect(source, actor, out, workers, count, horizon, supplement=False):
    rows = selected(source, supplement)
    cfg = dict(
        mode=MODE,
        count=count,
        horizon=horizon,
        rows=len(rows),
        checksums={
            str(p): digest(p)
            for p in [
                actor,
                "v115.json",
                "train.json",
                "names.json",
                source / "settings.json",
            ]
        },
    )
    if supplement:
        cfg["supplement"] = True
    manifest(out, cfg)
    groups = defaultdict(list)
    for i, r in enumerate(rows):
        groups[tuple(r["pair"])].append((i, r))

    def job(group):
        pair, items = group
        h = None
        try:
            for i, r in items:
                path = out / f"{i:04}.json.gz"
                if path.exists():
                    d = read(path)
                    if (d["seed"], d["i"], d["obs"], d["alt"]) != (
                        r["seed"],
                        r["i"],
                        fingerprint(r),
                        r["alt"],
                    ):
                        raise ValueError("stale result")
                    continue
                if h is None:
                    h = Host("train.json", pair, "115", MODE, actor=actor)
                root = h.ask("seek", r["seed"], 2, r["i"])
                check_root(r, root)
                attempts = compare(h, root, r["alt"], count=count, horizon=horizon)
                d = dict(
                    seed=r["seed"],
                    pair=pair,
                    i=r["i"],
                    obs=fingerprint(root),
                    alt=r["alt"],
                    base=r["base"],
                    original_gain=r["gain"],
                    attempts=attempts,
                )
                save(path, d)
                print(i, r["ask"], r["gain"], dict(measure(attempts)), flush=True)
        finally:
            if h is not None:
                h.close()

    with ThreadPoolExecutor(workers) as pool:
        list(pool.map(job, sorted(groups.items(), key=lambda g: -len(g[1]))))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for key in ("source", "actor", "out"):
        p.add_argument(key, type=Path)
    p.add_argument("--workers", type=int, default=5)
    p.add_argument("--count", type=int, default=5)
    p.add_argument("--horizon", type=int, default=10)
    p.add_argument("--supplement", action="store_true")
    collect(**vars(p.parse_args()))
