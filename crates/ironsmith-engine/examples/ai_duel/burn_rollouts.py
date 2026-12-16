"""Fork only validated discard and target choices on designated training lists."""

import json, subprocess, argparse, select
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from outcome_games import digest, verify, fork_indices
from strategy_pool import identity


def schedule(data, blocks):
    decks = data["decks"]
    if (
        blocks < 1
        or blocks > 5
        or len(decks) != 14
        or len(set(map(identity, decks))) != 14
        or any(
            d["split"] != "train"
            or d["format"] != "pauper"
            or (d["style"] == "aggro") != (i < 8)
            for i, d in enumerate(decks)
        )
    ):
        raise ValueError("expected eight training pilots and six opponents")
    return [
        (
            i,
            j,
            [
                64100000 + block * 10000 + 100 * i + 2 * (j - 8) + seat
                for block in range(blocks)
                for seat in (0, 1)
            ],
        )
        for i in range(8)
        for j in range(8, 14)
    ]


def play(binary, pool, model, pair, seeds, limit):
    cmd = [binary, "burn-probe", pool, *map(str, pair), model, model]
    result = []
    with subprocess.Popen(
        cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True
    ) as worker:

        def game(seed, probe):
            print(json.dumps([seed, 2, probe]), file=worker.stdin, flush=True)
            if not select.select([worker.stdout], [], [], 180)[0]:
                worker.kill()
                raise TimeoutError((pair, seed, probe))
            g = json.loads(worker.stdout.readline())
            if (
                g["pair"] != pair
                or (g["seed"], g["seat"], g["probe"]) != (seed, 2, probe)
                or g["error"]
                or g["winner"] not in [0, 1]
            ):
                raise ValueError((pair, seed, probe, g.get("error")))
            return {
                k: g[k]
                for k in [
                    "seed",
                    "probe",
                    "winner",
                    "turn",
                    "menus",
                    "discarded_plans",
                    "error",
                ]
            }

        for seed in seeds:
            base = game(seed, 0)
            branches = []
            for probe in fork_indices(base["menus"], limit, seed):
                b = game(seed, probe)
                b["error"] = verify(base, b, probe)
                branches.append(b)
            result.append(dict(pair=pair, base=base, branches=branches))
    return result


def run(args):
    data = json.loads(args.pool.read_bytes())
    jobs = schedule(data, args.blocks)
    meta = {k: digest(getattr(args, k)) for k in ["binary", "pool", "model"]}
    with args.out.open("x") as f, ThreadPoolExecutor(max_workers=args.workers) as pool:

        def collect(job):
            i, j, seeds = job
            return play(args.binary, args.pool, args.model, [i, j], seeds, args.limit)

        for group in pool.map(collect, jobs):
            for item in group:
                print(
                    json.dumps(dict(meta=meta, **item), separators=(",", ":")),
                    file=f,
                    flush=True,
                )
            print(
                group[0]["pair"],
                len(group),
                sum(len(r["branches"]) for r in group),
                flush=True,
            )


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    for k in ["binary", "pool", "model", "out"]:
        p.add_argument(k, type=Path)
    p.add_argument("--blocks", type=int, default=2)
    p.add_argument("--limit", type=int, default=4)
    p.add_argument("--workers", type=int, default=4)
    run(p.parse_args())
