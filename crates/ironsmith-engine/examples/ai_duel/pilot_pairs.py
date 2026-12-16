"""Hold the opponent constant while swapping only the pilot of a designated deck."""

from concurrent.futures import ThreadPoolExecutor, as_completed
from pathlib import Path
import json, argparse, subprocess, random
from outcome_games import digest
from strategy_bench import deck_at
from strategy_pool import identity, RULES


def schedule(data, first, rounds):
    decks = data["decks"]
    if not 0 <= first < 1000 or not 1 <= rounds <= 100 or len(decks) > 5000:
        raise ValueError("invalid round or pool size")
    if len(set(map(identity, decks))) != len(decks) or any(
        d["split"] != "test" for d in decks
    ):
        raise ValueError("expected unique test decks")
    styles = data.get("pilot_styles", ["combo"])
    if (
        not isinstance(styles, list)
        or not styles
        or len(set(styles)) != len(styles)
        or not set(styles) <= RULES.keys()
    ):
        raise ValueError("unknown or repeated pilot style")
    pilots = [i for i, d in enumerate(decks) if d["style"] in styles]
    if set(styles) != {decks[i]["style"] for i in pilots}:
        raise ValueError("missing pilot style")
    if not pilots:
        raise ValueError("missing pilots")
    jobs = []
    for i in pilots:
        others = [
            j
            for j, d in enumerate(decks)
            if d["format"] == decks[i]["format"] and d["style"] not in styles
        ]
        if len(others) < rounds:
            raise ValueError("not enough distinct opponents")
        rng = random.Random(340000 + first * 5000 + i)
        rng.shuffle(others)
        for turn, j in enumerate(others[:rounds]):
            jobs.append(([i, j], 34000000 + (first + turn) * 10000 + 2 * i))
    return jobs


def check(row):
    pair, seed = row["pair"], row["seed"]
    if row["error"]:
        raise ValueError("incomplete pair")
    if len(row["games"]) != 4:
        raise ValueError("missing controls")
    for g, (s, p) in zip(
        row["games"], [(seed, 2), (seed, 0), (seed + 1, 2), (seed + 1, 1)]
    ):
        if (
            g["pair"] != pair
            or g["seed"] != s
            or g["seat"] != p
            or g["probe"]
            or g["error"]
            or g["winner"] not in (0, 1, None)
            or deck_at(pair, s, s & 1) != pair[0]
        ):
            raise ValueError("bad game")
    return True


def run(args):
    data = json.loads(args.pool.read_bytes())
    meta = {k: digest(getattr(args, k)) for k in ("pool", "base", "new", "binary")}
    jobs = schedule(data, args.first, args.rounds)

    def play(job):
        pair, seed = job
        row = dict(pair=pair, seed=seed, meta=meta, error=None, games=[])
        cmd = [
            args.binary.resolve(),
            "tournament",
            args.pool,
            *map(str, pair),
            args.base,
            args.new,
        ]
        req = "".join(
            json.dumps([seed + p, s, 0]) + "\n" for p in [0, 1] for s in [2, p]
        )
        try:
            proc = subprocess.run(
                cmd,
                text=True,
                input=req,
                capture_output=True,
                check=True,
                timeout=args.timeout,
            )
            for g in map(json.loads, proc.stdout.splitlines()):
                row["games"].append(
                    {
                        k: g[k]
                        for k in (
                            "pair",
                            "seed",
                            "seat",
                            "winner",
                            "probe",
                            "error",
                            "turn",
                            "events",
                            "cycle_breaks",
                            "discarded_plans",
                        )
                    }
                )
            check(row)
        except (subprocess.SubprocessError, ValueError) as e:
            row["error"] = str(e)
        return row

    with args.output.open("x") as f, ThreadPoolExecutor(args.workers) as pool:
        for fut in as_completed([pool.submit(play, j) for j in jobs]):
            r = fut.result()
            print(json.dumps(r, separators=(",", ":")), file=f, flush=True)
            print(r["pair"], r["seed"], r["error"] or "ok", flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    for k in ("binary", "pool", "base", "new", "output"):
        p.add_argument(k, type=Path)
    p.add_argument("--first", type=int, default=0)
    p.add_argument("--rounds", type=int, default=2)
    p.add_argument("--workers", type=int, default=4)
    p.add_argument("--timeout", type=int, default=420)
    run(p.parse_args())
