"""Freeze the earliest divergent opener by deck and seat before playing either game."""

import argparse, json, subprocess
from concurrent.futures import ThreadPoolExecutor
from collections import Counter
from pathlib import Path
from outcome_games import digest


def select(rows, start, seat, count):
    if len(rows) != count:
        raise ValueError("partial contrast")
    hits = []
    for j, row in enumerate(rows):
        if (
            row["seed"] != start + 2 * j
            or row["seat"] != seat
            or len(row["redraw"]) != 2
            or not all(type(b) == bool for b in row["redraw"])
        ):
            raise ValueError("wrong schedule")
        if row["redraw"][0] != row["redraw"][1]:
            hits.append(row)
    return dict(count=count, different=len(hits), selected=hits[0] if hits else None)


def invoke(a, mode, i, requests):
    proc = subprocess.run(
        [a.binary.resolve(), mode, a.pool, "0", str(i), a.base, a.new],
        input="".join(json.dumps(r) + "\n" for r in requests),
        text=True,
        capture_output=True,
        check=True,
        timeout=420,
    )
    return list(map(json.loads, proc.stdout.splitlines()))


def validate(result, seat, idx):
    choice = result["selected"]
    if not choice:
        return None
    games = result["games"]
    if len(games) != 2:
        raise ValueError("incomplete matched games")
    scores = []
    for g, s, want in zip(games, [2, seat], choice["redraw"]):
        if (
            g["seed"] != choice["seed"]
            or g["pair"] != [0, idx]
            or g["seat"] != s
            or g["probe"]
            or g["error"]
            or g["winner"] not in (0, 1, None)
        ):
            raise ValueError("invalid result")
        if bool(g["events"][seat].get("mulligans")) != want:
            raise ValueError("wrong opening action")
        scores.append(0.5 if g["winner"] is None else int(g["winner"] == seat))
    return scores[1] - scores[0]


def run(a):
    meta = {k: digest(getattr(a, k)) for k in ("base", "new", "binary", "pool")}
    data = json.loads(a.pool.read_bytes())
    jobs = list(range(1, len(data["decks"])))
    if not jobs:
        raise ValueError("missing opponents")

    def freeze(i):
        out = []
        for seat in [0, 1]:
            # Odd seeds put the first deck in the second seat.
            start = a.round * 1000000 + i * 1000 + seat
            req = [[start + 2 * j, seat, 0] for j in range(a.count)]
            out.append(
                dict(
                    idx=i,
                    seat=seat,
                    **select(invoke(a, "contrast", i, req), start, seat, a.count)
                )
            )
        return out

    def play(i):
        rows = plans[i - 1]
        req = [
            [row["selected"]["seed"], s, 0]
            for row in rows
            if row["selected"]
            for s in (2, row["seat"])
        ]
        try:
            games = invoke(a, "tournament", i, req) if req else []
            if len(games) != len(req):
                raise ValueError("missing results")
            for row in rows:
                row["games"] = []
                if row["selected"]:
                    row["games"] = games[:2]
                    games = games[2:]
                row["delta"] = validate(row, row["seat"], i)
        except (ValueError, subprocess.SubprocessError) as e:
            for row in rows:
                row.update(error=str(e), delta=None)
        print(i, [row["delta"] for row in rows], flush=True)
        return rows

    with ThreadPoolExecutor(a.workers) as pool:
        plans = list(pool.map(freeze, jobs))
        with a.output.with_suffix(".schedule.json").open("x") as f:
            json.dump(dict(meta=meta, plans=plans), f, sort_keys=True)
        with a.output.open("x") as f:
            for group in pool.map(play, jobs):
                for row in group:
                    print(json.dumps(dict(row, meta=meta)), file=f, flush=True)
    print(Counter(row.get("delta") for group in plans for row in group))


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    for k in ["binary", "pool", "base", "new", "output"]:
        p.add_argument(k, type=Path)
    p.add_argument("--workers", type=int, default=3)
    p.add_argument("--count", type=int, choices=range(1, 501), default=36)
    p.add_argument("--round", type=int, default=33)
    run(p.parse_args())
