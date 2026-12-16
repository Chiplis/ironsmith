"""Paired, pre-scheduled Aluren tests. Every deal is retained in both arms."""

import argparse
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import math
from pathlib import Path
import random
import subprocess


def load(file):
    return json.loads(file.read_bytes())


def sha(file):
    return hashlib.sha256(file.read_bytes()).hexdigest()


def schedule(decks, round_id):
    if round_id not in (0, 1):
        raise ValueError("invalid panel")
    expected = ["mtgtop8-91257-893077", "mtgtop8-91147-892294"][round_id]
    if decks[3]["id"] != expected or not all(
        decks[3]["main"].get(k) for k in ["Aluren", "Acererak the Archlich"]
    ):
        raise ValueError("wrong pilot")
    seen = set()
    jobs = []
    for i, d in enumerate(decks):
        if d["format"] != "legacy":
            continue
        key = tuple(sorted(d["main"].items()))
        if (
            key in seen
            or d["split"] != "test"
            or sum(d["main"].values()) != 60
            or min(d["main"].values()) < 1
        ):
            raise ValueError("duplicate, incomplete or training list")
        seen.add(key)
        if i != 3:
            jobs.append(
                [
                    i,
                    [
                        770000000 + round_id * 100000 + 100 * i + j
                        for j in range(4 if not round_id else 8)
                    ],
                ]
            )
    if len(jobs) != (13 if not round_id else 20):
        raise ValueError("incomplete opponent panel")
    return jobs


def requests(seeds):
    return [[s, p, 0] for s in seeds for p in (2, s % 2)]


def simulate(binary, destination, pool, base, candidate, round_id, workers):
    jobs = schedule(load(pool)["decks"], round_id)
    check_variant(base, candidate)
    dest = destination
    dest.mkdir()
    (dest / "manifest.json").write_text(
        json.dumps(
            dict(
                round_id=round_id,
                jobs=jobs,
                sha=[sha(f) for f in [binary, pool, base, candidate]],
            ),
            indent=2,
        )
    )

    def play(job):
        i, seeds = job
        args = [binary.resolve(), "tournament", pool, "3", str(i), base, candidate]
        with open(dest / f"{i}.jsonl", "x") as f, open(dest / f"{i}.log", "x") as e:
            text = "".join(json.dumps(row) + "\n" for row in requests(seeds))
            subprocess.run(
                args,
                input=text,
                stdout=f,
                stderr=e,
                text=True,
                check=True,
                timeout=1200,
            )
        print("finished", i, flush=True)

    with ThreadPoolExecutor(workers) as threads:
        list(threads.map(play, jobs))


def check_variant(base, candidate):
    old, new = map(load, [base, candidate])
    if (
        old.get("outcome_version") != 73
        or "venture" in old
        or new.get("outcome_version") not in (73, 76)
        or new != dict(old, venture="drain-v1", outcome_version=new["outcome_version"])
    ):
        raise ValueError("policy change outside the specified intervention")


def paired(i, seeds, games):
    if len(games) != 2 * len(seeds):
        raise ValueError("missing or extra games")
    for g, (s, seat, probe) in zip(games, requests(seeds), strict=True):
        if (
            (g["seed"], g["seat"], g["probe"], g["pair"]) != (s, seat, probe, [3, i])
            or g["error"] is not None
            or g["winner"] not in (0, 1)
        ):
            raise ValueError("wrong game or missing result")
        for actor in range(2):
            if actor != seat and any(
                k.startswith("venture_") for k in g["events"][actor]
            ):
                raise ValueError("intervention leaked to baseline")
    for old, new in zip(games[::2], games[1::2], strict=True):
        p = new["seat"]
        a, b = old["winner"] == p, new["winner"] == p
        if any(
            old["events"][i].get("mulligans") != new["events"][i].get("mulligans")
            for i in (0, 1)
        ):
            raise ValueError("mulligans diverged")
        cast = new["events"][p].get("venture_cast", 0)
        yield p, Counter(
            deals=1,
            old=a,
            new=b,
            gain=b and not a,
            loss=a and not b,
            guarded_old=old["cycle_breaks"] > 0,
            guarded_new=new["cycle_breaks"] > 0,
            clean_gain=b and not a and old["cycle_breaks"] == new["cycle_breaks"] == 0,
            clean_loss=a and not b and old["cycle_breaks"] == new["cycle_breaks"] == 0,
            clean_pairs=old["cycle_breaks"] == new["cycle_breaks"] == 0,
            attempted=cast > 0,
            won_attempt=cast > 0 and b,
            long_chain=cast > 16,
            won_long=cast > 16 and b,
            discarded_old=old["discarded_plans"],
            discarded_new=new["discarded_plans"],
        )


def summarize(dest, pool, base, candidate, round_id):
    check_variant(base, candidate)
    decks = load(pool)["decks"]
    jobs = schedule(decks, round_id)
    meta = load(dest / "manifest.json")
    if (
        meta["round_id"] != round_id
        or jobs != meta["jobs"]
        or meta["sha"][1:] != list(map(sha, [pool, base, candidate]))
        or {p.name for p in dest.glob("*.jsonl")} != {f"{i}.jsonl" for i, _ in jobs}
    ):
        raise ValueError("schedule or input drift")
    groups = defaultdict(Counter)
    diffs = []
    for i, seeds in jobs:
        rows = list(map(json.loads, (dest / f"{i}.jsonl").read_text().splitlines()))
        for seat, c in paired(i, seeds, rows):
            for key in (
                "all",
                "seat/" + str(seat),
                "style/" + decks[i]["style"],
                "list/" + str(i),
            ):
                groups[key].update(c)
        counts = groups["list/" + str(i)]
        diffs.append((counts["new"] - counts["old"]) / counts["deals"])
    rng = random.Random(760036)
    n = len(diffs)
    samples = sorted(sum(rng.choices(diffs, k=n)) / n for _ in range(10000))
    up, down = sum(x > 0 for x in diffs), sum(x < 0 for x in diffs)
    sign = min(
        1,
        2
        * sum(math.comb(up + down, i) for i in range(min(up, down) + 1))
        / 2 ** (up + down),
    )
    return dict(
        groups=dict(groups),
        improved=up,
        tied=n - up - down,
        declined=down,
        sign=sign,
        opponent_interval=[samples[249], samples[9749]],
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    for name in ("destination", "pool", "base", "candidate"):
        p.add_argument(name, type=Path)
    p.add_argument("--run", type=int, required=True, choices=[0, 1])
    p.add_argument("--play", type=Path)
    p.add_argument("--workers", type=int, default=3)
    cfg = p.parse_args()
    args = (cfg.destination, cfg.pool, cfg.base, cfg.candidate, cfg.run)
    if cfg.play:
        simulate(cfg.play, *args, cfg.workers)
    print(json.dumps(summarize(*args), indent=2, sort_keys=True))
