"""Large, fresh evaluation panels with sequential testing.

Earlier panels had 96-236 games and were reused for selection, so a real
2-4 point change was invisible. This tool fixes the protocol:

  build     pick decklists never used by an archived manifest (by id and by
            exact mainboard), at most one list per archetype name per format
  schedule  fix random within-format deck pairs and shuffle seeds up front
  run       play every deal twice (candidate in seat 0, then seat 1) against
            the baseline in the other seat; resumable, one process per pair
  report    per-deal score, paired bootstrap CI, GSPRT verdict; with --vs,
            the paired difference between two candidates on the same deals

A deal's score is the candidate's mean points over both seats (win 1, draw
or turn cap 0.5, loss 0). Games with an engine error drop the whole deal.
Swapping seats on one shuffle already cancels deck and deal strength, so a
baseline-vs-baseline control game is optional (--control).

Example (from the repository root):
  src=crates/ironsmith-engine/examples/ai_duel
  bin=target/release/examples/ai_duel
  python3 $src/panel.py build $bin panel.json --exclude old/*.json --per-format 24
  python3 $src/panel.py schedule panel.json schedule.json --deals 1200 --seed 7
  python3 $src/panel.py run $bin panel.json schedule.json v115.json guide:144:2:4:0 out/base
  python3 $src/panel.py report out/base
"""

import argparse
import os
import collections
import hashlib
import json
import math
import random
import subprocess
import sys
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from catalog_decks import FORMATS, source, supported  # noqa: E402

LAYOUTS = ("normal", "saga", "class", "leveler", "prototype", "case")


def _key(main):
    return tuple(sorted(main.items()))


def build(args):
    root = Path(args.root)
    used_ids, used_mains = set(), set()
    for path in args.exclude:
        for deck in json.loads(Path(path).read_text()).get("decks", []):
            used_ids.add(deck.get("id"))
            used_mains.add(_key(deck["main"]))
    pool, names = {}, set()
    for fmt in FORMATS:
        folder = root / "catalog" / fmt
        by_list = {}
        for entry in json.loads((folder / "index.json").read_text())["decks"]:
            d = json.loads((folder / entry["detail"]).read_text())
            main = collections.Counter()
            for row in d["mainboard"]:
                main[row["name"]] += row["count"]
            if sum(main.values()) != 60 or d.get("commanders"):
                continue
            key = _key(main)
            if d["id"] in used_ids or key in used_mains:
                continue
            by_list.setdefault(key, dict(id=d["id"], name=d["name"], format=fmt, main=dict(key)))
            names.update(main)
        pool[fmt] = list(by_list.values())
    cards = {}
    with (root / args.cards).open() as src:
        for line in src:
            if not line.lstrip().startswith("{"):
                continue
            c = json.loads(line.strip().rstrip(","))
            if c["name"] in names and c.get("layout") in LAYOUTS:
                cards[c["name"]] = source(c)
    candidates = {f: [d for d in ds if d["main"].keys() <= cards.keys()] for f, ds in pool.items()}
    needed = {k for ds in candidates.values() for d in ds for k in d["main"]}
    failures = supported(args.binary, {k: cards[k] for k in needed})
    selected, stats = [], {}
    for fmt, decks in candidates.items():
        valid = [d for d in decks if d["main"].keys().isdisjoint(failures)]
        # Hash order: representative of the catalog, independent of results.
        valid.sort(key=lambda d: hashlib.sha256(f"{args.salt}:{d['id']}".encode()).hexdigest())
        distinct = {}
        for deck in valid:
            distinct.setdefault(deck["name"].casefold(), deck)
        sample = list(distinct.values())[: args.per_format]
        for d in sample:
            d["split"] = "panel"
        selected.extend(sample)
        stats[fmt] = dict(unused=len(pool[fmt]), compiled=len(valid), selected=len(sample))
        print(fmt, stats[fmt], file=sys.stderr)
    subset = {k: cards[k] for d in selected for k in d["main"]}
    Path(args.out).write_text(
        json.dumps(dict(decks=selected, cards=subset, stats=stats, rejected=failures,
                        excluded=sorted(map(str, args.exclude))), ensure_ascii=False, sort_keys=True)
    )


def schedule(args):
    decks = json.loads(Path(args.panel).read_text())["decks"]
    by_fmt = collections.defaultdict(list)
    for i, d in enumerate(decks):
        by_fmt[d["format"]].append(i)
    rng = random.Random(args.seed)
    fmts = sorted(f for f, ids in by_fmt.items() if len(ids) >= 2)
    deals = []
    for n in range(args.deals):
        fmt = fmts[n % len(fmts)]
        a, b = rng.sample(by_fmt[fmt], 2)
        deals.append(dict(deal=n, format=fmt, pair=[a, b], seed=args.seed * 1_000_000 + n))
    Path(args.out).write_text(json.dumps(dict(panel=args.panel, seed=args.seed, deals=deals)))


def _load_rows(out):
    rows = {}
    for path in sorted(Path(out).glob("games-*.jsonl")):
        for line in path.read_text().splitlines():
            if line.strip():
                r = json.loads(line)
                rows[(tuple(r["pair"]), r["seed"], r["seat"])] = r
    return rows


def run(args):
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    meta = dict(binary=str(args.binary), panel=args.panel, schedule=args.schedule,
                baseline=args.baseline, candidate=args.candidate, h2h=args.h2h)
    (out / "run.json").write_text(json.dumps(meta, indent=1))
    deals = json.loads(Path(args.schedule).read_text())["deals"]
    if args.limit:
        deals = deals[args.start : args.start + args.limit]
    else:
        deals = deals[args.start :]
    done = _load_rows(out)
    seats = [2] if args.record else [0, 1] + ([2] if args.control else [])
    if args.record and args.h2h:
        # Self-play: swapping identical controllers replays the same game.
        seats = [0]
    jobs = collections.defaultdict(list)
    for d in deals:
        for seat in seats:
            if (tuple(d["pair"]), d["seed"], seat) not in done:
                jobs[tuple(d["pair"])].append([d["seed"], seat, 0])
    mode = "guide-data" if args.record else "guide" if args.candidate.startswith("guide:") else "catalog"
    if args.h2h:
        # Controllers by name (head-to-head): baseline and candidate are bots
        # such as "ironsmith" or "ironsmith:worlds=5"; the seat says where the
        # candidate sits, the other seat is the baseline.
        mode = "head-to-head"
    lock = threading.Lock()
    total = sum(len(v) for v in jobs.values())
    progress = dict(n=0, t=time.time())

    def work(item):
        (left, right), lines = item
        name = out / f"games-{left}-{right}.jsonl"
        cmd = [args.binary, mode, args.panel, str(left), str(right), args.baseline, args.candidate]
        feed = lines
        if args.h2h:
            cmd = [args.binary, mode, args.panel, str(left), str(right), args.h2h]
            pick = lambda seat: [args.candidate, args.baseline] if seat == 0 else [args.baseline, args.candidate]
            feed = [[seed, pick(seat)] for seed, seat, _ in lines]
        env = dict(os.environ, IRONSMITH_RECORD="1") if args.record and args.h2h else None
        proc = subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                stderr=subprocess.PIPE, text=True, env=env)
        proc.stdin.write("".join(json.dumps(x) + "\n" for x in feed))
        proc.stdin.close()
        got = 0
        with name.open("a") as f:
            for line in proc.stdout:
                if not line.startswith("{"):
                    continue
                r = json.loads(line)
                if args.h2h:
                    # head-to-head answers in input order and names no seat.
                    seat = lines[got][1]
                    r.update(seat=seat, guide=(r.get("stats") or [None, None])[seat],
                             coverage=(r.get("coverage") or [None, None])[seat])
                keep = {k: r.get(k) for k in ("pair", "seed", "seat", "winner", "error", "turn", "ms", "guide", "coverage", "samples", "menus", "reader") if k in r}
                f.write(json.dumps(keep) + "\n")
                f.flush()
                got += 1
                with lock:
                    progress["n"] += 1
                    if progress["n"] % 25 == 0:
                        rate = progress["n"] / (time.time() - progress["t"])
                        print(f"{progress['n']}/{total} games, {rate * 60:.1f}/min", file=sys.stderr, flush=True)
        err = proc.stderr.read()
        if proc.wait() != 0 or got != len(lines):
            # Record a process failure for every unplayed game of this pair.
            with name.open("a") as f:
                for seed, seat, _ in lines[got:]:
                    f.write(json.dumps(dict(pair=[left, right], seed=seed, seat=seat, winner=None,
                                            error="process: " + err[-300:])) + "\n")

    with ThreadPoolExecutor(args.workers) as pool:
        list(pool.map(work, jobs.items()))  # schedule order


def points(row):
    if row.get("error"):
        return None
    if row["winner"] is None:
        return 0.5
    return 1.0 if row["winner"] == row["seat"] else 0.0


def deal_scores(out, schedule=None):
    rows = _load_rows(out)
    deals = {}
    for (pair, seed, seat), r in rows.items():
        if seat < 2:
            deals.setdefault((pair, seed), {})[seat] = r
    scores, errors = {}, 0
    for key, seats in deals.items():
        if len(seats) < 2:
            continue
        p = [points(seats[0]), points(seats[1])]
        if None in p:
            errors += 1
            continue
        scores[key] = sum(p) / 2
    return scores, errors, rows


def bootstrap(values, reps=4000, seed=1):
    rng = random.Random(seed)
    n = len(values)
    means = sorted(sum(rng.choice(values) for _ in range(n)) / n for _ in range(reps))
    return means[int(0.025 * reps)], means[int(0.975 * reps)]


def gsprt(values, s0, s1, alpha=0.05, beta=0.05):
    """Generalized SPRT on per-deal means (normal approximation, as fishtest)."""
    n = len(values)
    if n < 2:
        return 0.0, "continue"
    mean = sum(values) / n
    # Most paired deals tie (0.5): floor the variance so a short run of ties
    # cannot produce an extreme likelihood ratio, and decide nothing before 100.
    var = max(sum((x - mean) ** 2 for x in values) / (n - 1), 2e-3)
    llr = n * (s1 - s0) * (2 * mean - s0 - s1) / (2 * var)
    lo, hi = math.log(beta / (1 - alpha)), math.log((1 - beta) / alpha)
    verdict = "continue" if n < 100 else "H1 accepted" if llr >= hi else "H0 accepted" if llr <= lo else "continue"
    return llr, verdict


def report(args):
    scores, errors, rows = deal_scores(args.out)
    vals = list(scores.values())
    res = dict(out=args.out, deals=len(vals), games=2 * len(vals), error_deals=errors)
    if vals:
        mean = sum(vals) / len(vals)
        lo, hi = bootstrap(vals)
        llr, verdict = gsprt(vals, args.s0, args.s1)
        ms = [r["ms"] for r in rows.values() if r.get("ms") is not None and r["seat"] < 2]
        guide = [r["guide"] for r in rows.values() if r.get("guide")]
        res.update(score=round(mean, 4), ci95=[round(lo, 4), round(hi, 4)],
                   sprt=dict(s0=args.s0, s1=args.s1, llr=round(llr, 3), verdict=verdict),
                   sec_per_game=round(sum(ms) / len(ms) / 1000, 2) if ms else None)
        if guide:
            res["guide_per_game"] = [round(sum(g[i] for g in guide) / len(guide), 1) for i in range(3)]
        by_fmt = collections.defaultdict(list)
        panel = json.loads(Path(json.loads((Path(args.out) / "run.json").read_text())["panel"]).read_text())
        for (pair, _), v in scores.items():
            by_fmt[panel["decks"][pair[0]]["format"]].append(v)
        res["by_format"] = {f: [len(v), round(sum(v) / len(v), 3)] for f, v in sorted(by_fmt.items())}
    if args.vs:
        other, _, _ = deal_scores(args.vs)
        common = sorted(set(scores) & set(other))
        diffs = [scores[k] - other[k] for k in common]
        if diffs:
            d = sum(diffs) / len(diffs)
            lo, hi = bootstrap(diffs)
            llr, verdict = gsprt([0.5 + x / 2 for x in diffs], 0.5, 0.5 + (args.s1 - args.s0) / 2)
            res["vs"] = dict(other=args.vs, deals=len(diffs), diff=round(d, 4), ci95=[round(lo, 4), round(hi, 4)],
                             better=sum(x > 0 for x in diffs), worse=sum(x < 0 for x in diffs),
                             sprt=dict(llr=round(llr, 3), verdict=verdict))
    print(json.dumps(res, indent=1))


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    b = sub.add_parser("build")
    b.add_argument("binary")
    b.add_argument("out")
    b.add_argument("--exclude", nargs="*", default=[])
    b.add_argument("--per-format", type=int, default=24)
    b.add_argument("--root", default="web/ui/public")
    b.add_argument("--cards", default="../../../cards.json")
    b.add_argument("--salt", default="panel-2026-12")
    s = sub.add_parser("schedule")
    s.add_argument("panel")
    s.add_argument("out")
    s.add_argument("--deals", type=int, default=1200)
    s.add_argument("--seed", type=int, default=7)
    r = sub.add_parser("run")
    for k in ("binary", "panel", "schedule", "baseline", "candidate", "out"):
        r.add_argument(k)
    r.add_argument("--workers", type=int, default=3)
    r.add_argument("--limit", type=int, default=0)
    r.add_argument("--start", type=int, default=0, help="skip the first deals (fresh confirmation)")
    r.add_argument("--control", action="store_true")
    r.add_argument("--h2h", metavar="V115.json", help="play named controllers with head-to-head")
    # Self-play data for train_guide_value.py: the search on both seats (seat 2).
    r.add_argument("--record", action="store_true")
    p = sub.add_parser("report")
    p.add_argument("out")
    p.add_argument("--vs")
    p.add_argument("--s0", type=float, default=0.50)
    p.add_argument("--s1", type=float, default=0.53)
    args = ap.parse_args()
    dict(build=build, schedule=schedule, run=run, report=report)[args.cmd](args)


if __name__ == "__main__":
    main()
