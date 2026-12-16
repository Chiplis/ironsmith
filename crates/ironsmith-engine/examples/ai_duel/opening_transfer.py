"""First policy disagreement per constructed list and seat on a frozen schedule."""

from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import argparse, json, subprocess, random
from strategy_pool import identity, RULES
from opening_pairs import select
from outcome_games import digest
from report_outcome import sign_test


def schedule(data, run):
    decks = data["decks"]
    if len(set(map(identity, decks))) != len(decks) or not 0 <= run < 100:
        raise ValueError("bad schedule")
    jobs = []
    for i, d in enumerate(decks):
        if (
            d["split"] != "test"
            or d["style"] not in RULES
            or sum(d["main"].values()) != 60
        ):
            raise ValueError("need complete reserved lists")
        others = [
            j
            for j, other in enumerate(decks)
            if d["format"] == other["format"] and d["style"] != other["style"]
        ]
        random.Random(740000 + run * 1000 + i).shuffle(others)
        if not others:
            raise ValueError("no cross-strategy opponent")
        jobs.append([i, others[0]])
    return jobs


def request(binary, mode, pool, pair, base, new, req):
    args = [binary, mode, pool, *map(str, pair), base, new]
    inp = "".join(json.dumps(x) + "\n" for x in req)
    p = subprocess.run(
        args, input=inp, text=True, capture_output=True, timeout=600, check=True
    )
    rows = list(map(json.loads, p.stdout.splitlines()))
    if len(rows) != len(req):
        raise ValueError("incomplete output")
    return rows


def first(run, i, p):
    return 74000000 + run * 100000 + 100 * i + p


def chosen(r, run, count):
    if len(r["screen"]) != 2 or not 1 <= count <= 50:
        raise ValueError("bad screen")
    return [
        select(screen, first(run, r["pair"][0], p), p, count)["selected"]
        for p, screen in enumerate(r["screen"])
    ]


def run(binary, pool, base, new, path, round_id, count, workers):
    schedule_rows = schedule(json.loads(pool.read_bytes()), round_id)
    meta = [digest(f) for f in (binary, pool, base, new)]

    def screen(pair):
        req = [
            [first(round_id, pair[0], p) + 2 * j, p, 0]
            for p in range(2)
            for j in range(count)
        ]
        rows = request(binary, "contrast", pool, pair, base, new, req)
        r = dict(meta=meta, pair=pair, screen=[rows[:count], rows[count:]])
        chosen(r, round_id, count)
        return r

    def play(r):
        req = [
            [c["seed"], s, 0]
            for p, c in enumerate(chosen(r, round_id, count))
            if c
            for s in [2, p]
        ]
        games = (
            request(binary, "tournament", pool, r["pair"], base, new, req)
            if req
            else []
        )
        return dict(r, games=games)

    with ThreadPoolExecutor(workers) as threads:
        rows = list(threads.map(screen, schedule_rows))
        path.with_suffix(".screen").write_text(json.dumps(rows, separators=(",", ":")))
        print(
            "screen",
            sum(bool(x) for r in rows for x in chosen(r, round_id, count)),
            flush=True,
        )
        with path.open("x") as f:
            for r in threads.map(play, rows):
                print(json.dumps(r, separators=(",", ":")), file=f, flush=True)


def audit(data, rows, meta, run, count):
    groups = defaultdict(Counter)
    net = Counter()
    for pair, r in zip(schedule(data, run), rows, strict=True):
        if r["pair"] != pair or r["meta"] != meta:
            raise ValueError("metadata or pair mismatch")
        d = data["decks"][pair[0]]
        games = iter(r["games"])
        for p, c in enumerate(chosen(r, run, count)):
            keys = [
                "all",
                "style/" + d["style"],
                "format/" + d["format"],
                "seat/" + str(p),
            ]
            for key in keys:
                groups[key].update(
                    screened=count,
                    disagreements=sum(
                        x["redraw"][0] != x["redraw"][1] for x in r["screen"][p]
                    ),
                )
            if not c:
                continue
            wins = []
            for seat, redraw in zip((2, p), c["redraw"], strict=True):
                g = next(games, None)
                if (
                    not g
                    or g["seed"] != c["seed"]
                    or g["seat"] != seat
                    or g["pair"] != pair
                    or g["error"]
                    or g["probe"]
                    or bool(g["events"][p].get("mulligans")) != redraw
                ):
                    raise ValueError("wrong game or opening")
                wins.append(0.5 if g["winner"] is None else int(g["winner"] == p))
                if g["winner"] not in (0, 1, None):
                    raise ValueError("bad winner")
            a, b = wins
            net[pair[0]] += b - a
            for key in keys + ["redraw" if c["redraw"][1] else "keep"]:
                groups[key].update(
                    deals=1,
                    old_points=a,
                    new_points=b,
                    gain=b > a,
                    loss=a > b,
                    undecided=0.5 in wins,
                )
        if next(games, None) != None:
            raise ValueError("extra game")
    better = sum(x > 0 for x in net.values())
    worse = sum(x < 0 for x in net.values())
    return dict(
        groups=groups,
        by_list=net,
        better=better,
        worse=worse,
        list_p=sign_test(better, worse),
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    for k in ["binary", "pool", "base", "new", "path"]:
        p.add_argument(k, type=Path)
    p.add_argument("--run", type=int, required=True)
    p.add_argument("--count", type=int, default=32)
    p.add_argument("--workers", type=int, default=3)
    a = p.parse_args()
    run(a.binary.resolve(), a.pool, a.base, a.new, a.path, a.run, a.count, a.workers)
    print(
        json.dumps(
            audit(
                json.loads(a.pool.read_bytes()),
                map(json.loads, a.path.open()),
                [digest(k) for k in (a.binary, a.pool, a.base, a.new)],
                a.run,
                a.count,
            )
        )
    )
