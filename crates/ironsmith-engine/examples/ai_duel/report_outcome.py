"""Make a disjoint evaluation manifest and audit complete seat-swapped matches."""

import argparse
import json
import math
from collections import Counter, defaultdict
from pathlib import Path
from outcome_games import digest, schedule


def deck_key(entry):
    # Exclude identical main decks even if their commanders differ.
    return json.dumps(entry["main"], sort_keys=True)


def heldout(original, extra):
    cards = original["cards"].copy()
    for name, src in extra["cards"].items():
        if name in cards and cards[name] != src:
            raise ValueError("conflicting card sources")
        cards[name] = src
    train = {deck_key(d) for d in original["decks"] if d["split"] == "train"}
    if any(d["split"] != "test" for d in extra["decks"]):
        raise ValueError("extra manifest must contain test decks only")
    decks = [d for d in original["decks"] + extra["decks"] if d["split"] == "test"]
    test = {deck_key(d) for d in decks}
    if len(test) != len(decks) or test & train:
        raise ValueError("repeated or training deck in evaluation")
    return dict(cards=cards, decks=decks)


def sign_test(a, b):
    n = a + b
    return min(1.0, 2 * sum(math.comb(n, i) for i in range(min(a, b) + 1)) / 2**n)


def audit(rows, expected, hashes):
    pending = set(expected)
    pairs = defaultdict(dict)
    failures = []
    counts = Counter()
    for row in rows:
        key = (row["format"], tuple(row["pair"]), row["seed"], row["seat"])
        if (
            key not in pending
            or row["probe"] != 0
            or row["mode"] != "tournament"
            or row["hashes"] != hashes
        ):
            raise ValueError("wrong model, unexpected or duplicate game")
        pending.remove(key)
        if row["error"]:
            failures.append([key, row["error"]])
            continue
        if row["winner"] not in (0, 1, None):
            raise ValueError("invalid winner")
        player = row["seat"]
        pairs[key[:-1]][player] = row
    by_format = defaultdict(Counter)
    matchup = Counter()
    changed_deals = []
    for key, seats in pairs.items():
        if set(seats) != {0, 1}:
            continue
        score = 0
        fmt, pair, seed = key
        for seat, r in seats.items():
            delta = 0 if r["winner"] is None else 1 if seat == r["winner"] else -1
            score += delta
            by_format[fmt][{1: "win", 0: "draw", -1: "loss"}[delta]] += 1
            counts.update(
                {k: n for k, n in r["events"][seat].items() if k.startswith("impact_")}
            )
        matchup[fmt, pair] += score
        by_format[fmt][
            "ahead" if score > 0 else "behind" if score < 0 else "split"
        ] += 1
        if score:
            changed_deals.append([fmt, pair, seed, score])
    totals = Counter()
    for c in by_format.values():
        totals.update(c)
    total = sum(totals[k] for k in ["win", "draw", "loss"])
    a = sum(p > 0 for p in matchup.values())
    b = sum(p < 0 for p in matchup.values())
    return dict(
        scheduled=len(expected),
        paired_games=total,
        missing=len(pending),
        failures=failures,
        complete=total == len(expected),
        totals=totals,
        formats=dict(sorted(by_format.items())),
        events=counts,
        points_rate=(totals["win"] + 0.5 * totals["draw"]) / total if total else None,
        decisive_deals=sorted(changed_deals),
        deal_p=sign_test(totals["ahead"], totals["behind"]),
        matchups=dict(ahead=a, behind=b, even=len(matchup) - a - b, p=sign_test(a, b)),
        hashes=hashes,
    )


def report(args):
    jobs = schedule(
        json.loads(args.manifest.read_text()),
        False,
        args.offset,
        args.pairs,
        args.deals,
    )
    expected = [
        (fmt, tuple(pair), seed, seat)
        for fmt, pair, seeds in jobs
        for seed in seeds
        for seat in [0, 1]
    ]
    hashes = {
        k: digest(getattr(args, k))
        for k in ("manifest", "baseline", "candidate", "binary")
    }
    with args.games.open() as f:
        result = audit(map(json.loads, f), expected, hashes)
    print(json.dumps(result, indent=2))
    if not result["complete"]:
        raise SystemExit(1)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    cmd = p.add_subparsers(dest="mode", required=True)
    c = cmd.add_parser("manifest")
    for k in ("original", "extra", "output"):
        c.add_argument(k, type=Path)
    c = cmd.add_parser("report")
    for k in ("binary", "manifest", "baseline", "candidate", "games"):
        c.add_argument(k, type=Path)
    for k, v in dict(offset=8, pairs=6, deals=2).items():
        c.add_argument("--" + k, type=int, default=v)
    args = p.parse_args()
    if args.mode == "manifest":
        data = heldout(
            json.loads(args.original.read_text()), json.loads(args.extra.read_text())
        )
        with args.output.open("x") as f:
            json.dump(data, f, separators=(",", ":"))
    else:
        report(args)
