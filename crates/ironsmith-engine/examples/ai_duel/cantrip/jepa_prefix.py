"""Replay a sequence one change at a time to locate outcome reversals."""

from concurrent.futures import ThreadPoolExecutor
import argparse
from pathlib import Path
import csv
import json

from jepa_advantage import points
from jepa_features import digest
from jepa_match import partial
from jepa_worlds import read, save, manifest


def attribute(ref, trial, extended=False):
    seat = trial["seat"]
    changes = trial["changes"]
    probes = {p["index"]: p for p in trial["probes"]}
    outcomes = {0: ref["end"]}

    def replay(n):
        if n not in outcomes:
            outcomes[n] = partial(ref["game"], trial, n)
        return outcomes[n]

    records = []
    for j, move in enumerate(changes, 1):
        p = probes[move["index"]]
        if p["observation"] != move["observation"] or p["chosen"] != move["choice"]:
            raise ValueError("unverified decision")
        if extended and "screen" not in p:
            continue
        pick = p["choices"].index(p["chosen"])
        previous = replay(j - 1)
        end = replay(j)
        delta = None
        if "winner" in previous and "winner" in end:
            delta = points(end["winner"], seat) - points(previous["winner"], seat)
        margin = [
            x["values"][pick] - x["values"][0] for x in p["trials"] if "values" in x
        ]
        records.append(
            dict(
                seed=trial["seed"],
                seat=seat,
                change=j,
                prompt=p["index"],
                turn=p["turn"],
                ask=p["ask"],
                teacher=p["names"][0],
                challenger=p["names"][pick],
                estimate=sum(margin) / len(margin),
                winner_before=previous.get("winner"),
                winner_after=end.get("winner"),
                gain=delta,
                prior_error=previous.get("error"),
                error=end.get("error"),
            )
        )
    return records


def run(refs, run_dir, workers, all_changes, extended=False):
    path = run_dir / ("extended-attribution" if extended else "attribution")
    manifest(
        path,
        dict(
            teacher=digest("actor"),
            run=digest(run_dir / "settings.json"),
            schedule=digest(refs / "settings.json"),
        ),
    )

    def task(src):
        i = int(src.name.split("-")[0])
        refpath = refs / f"{i:03}.json.gz"
        ref, d = read(refpath), read(src)
        if d["seed"] != ref["game"]["seed"]:
            raise ValueError("wrong deal")
        if not d["changes"]:
            return []
        if extended:
            if not any("screen" in p for p in d["probes"]):
                return []
        elif "error" in d["end"] or "error" in ref["end"]:
            return []
        elif not all_changes and d["end"]["winner"] == ref["end"]["winner"]:
            return []
        dst = path / src.name
        cfg = dict(ref=digest(refpath), run=digest(src))
        if not dst.exists():
            save(dst, dict(cfg=cfg, rows=attribute(ref, d, extended)))
        result = read(dst)
        if result["cfg"] != cfg:
            raise ValueError("stale attribution")
        return result["rows"]

    with ThreadPoolExecutor(workers) as pool:
        entries = [
            v
            for rows in pool.map(task, sorted(run_dir.glob("*.json.gz")))
            for v in rows
        ]
    if entries:
        filename = "extended.csv" if extended else "prefix.csv"
        for entry in entries:
            entry.setdefault("prior_error", None)
        with (run_dir / filename).open("w", newline="") as f:
            writer = csv.DictWriter(f, fieldnames=list(entries[0]))
            writer.writeheader()
            writer.writerows(entries)
    print(
        len(entries),
        "changes verified",
        sum(bool(e["gain"]) for e in entries),
        "swings",
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for arg in ("refs", "run_dir"):
        p.add_argument(arg, type=Path)
    p.add_argument("--workers", type=int, default=2)
    p.add_argument("--all-changes", action="store_true")
    p.add_argument("--extended", action="store_true")
    run(**vars(p.parse_args()))
