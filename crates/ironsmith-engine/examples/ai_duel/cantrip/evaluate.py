"""Replay held-out real constructed deals from both seats. Retain failed games."""

from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from functools import lru_cache
import json, sys, os
from pathlib import Path
from search import Host, Inference, game


@lru_cache(None)
def decks(path):
    return json.loads(Path(path).read_text())["decks"]


def key(d):
    return tuple(sorted(d["main"].items()))


def jobs():
    train = {key(d) for d in decks("train.json") if d["split"] == "train"}
    schedule = json.loads(Path("schedule.json").read_text())
    all_jobs = []
    for group in ("broad", "focus", "red"):
        counts = Counter()
        for f, pair, _ in schedule[group]:
            a, b = [decks(f)[i] for i in pair]
            if a["format"] != b["format"] or any(
                d["split"] != "test" or key(d) in train for d in (a, b)
            ):
                raise ValueError("holdout violation")
            fmt = a["format"]
            rank = counts[fmt]
            counts[fmt] += 1
            all_jobs.append(
                (
                    rank // (3 if group == "focus" else 1),
                    group == "red",
                    len(all_jobs),
                    group,
                    fmt,
                    f,
                    pair,
                )
            )
    for i, (_, _, _, group, fmt, f, pair) in enumerate(sorted(all_jobs)):
        yield i, group, fmt, f, pair, 124800000 + 101 * i


def run(ckpt, rival, budget, count, workers):
    net = Inference(ckpt)
    folder = Path(f"{Path(ckpt).stem}-vs-{rival}-b{budget}")
    folder.mkdir(exist_ok=True)

    def task(job):
        i, group, fmt, f, pair, seed = job
        out = folder / f"{i:03}.json"
        if out.exists():
            return
        h = Host(f, pair, rival)
        try:
            games = [game(h, net, seed, seat, budget) for seat in (0, 1)]
        finally:
            h.close()
        for g in games:
            g.update(
                file=f, pair=pair, group=group, format=fmt, rival=rival, budget=budget
            )
        tmp = out.with_suffix(f".{os.getpid()}.tmp")
        tmp.write_text(json.dumps(games))
        tmp.replace(out)
        print(
            i,
            fmt,
            [g["winner"] for g in games],
            [str(g["error"])[:80] for g in games],
            flush=True,
        )

    with ThreadPoolExecutor(workers) as pool:
        list(pool.map(task, list(jobs())[:count]))


if __name__ == "__main__":
    run(*sys.argv[1:3], *map(int, sys.argv[3:]))
