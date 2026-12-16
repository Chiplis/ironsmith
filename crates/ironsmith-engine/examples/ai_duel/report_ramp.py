"""Matched strategy reports for decks with all three named lands in the starting list."""

from collections import Counter, defaultdict
from pathlib import Path
import json, argparse
from strategy_bench import deck_at, audit, points
from outcome_games import digest
from report_outcome import sign_test

PIECES = {"Urza's Mine", "Urza's Power Plant", "Urza's Tower"}


def stats(g, seat):
    e = g["events"][seat]
    return dict(
        games=1,
        points=points(g["winner"], seat),
        mulligans=int(e.get("mulligans", 0) > 0),
        assembled4=int(e.get("trio_turn", 1000) <= 4),
        permanent5=int(e.get("large_permanent_turn", 1000) <= 5),
        map_attempts=e.get("trio_activate", 0),
        searches=e.get("trio_search", 0),
    )


def summarize(data, rounds):
    decks = data["decks"]
    metrics = defaultdict(lambda: defaultdict(Counter))
    seen = set()
    by_list = Counter()
    excluded = []
    changes = []
    for rows in rounds:
        for r in rows:
            seed = r["seed"]
            if seed in seen:
                raise ValueError("repeated seed")
            seen.add(seed)
            if r["error"]:
                excluded.append(seed)
                continue
            ctrl, *games = r["games"]
            for g in games:
                p = g["seat"]
                idx = deck_at(r["pair"], seed, p)
                d = decks[idx]
                if not PIECES <= d["main"].keys():
                    continue
                if PIECES <= decks[deck_at(r["pair"], seed, 1 - p)]["main"].keys():
                    raise ValueError("two eligible seats share a deal")
                a, b = stats(ctrl, p), stats(g, p)
                delta = b["points"] - a["points"]
                by_list[d["id"]] += delta
                label = "rescued" if delta > 0 else "lost" if delta < 0 else "unchanged"
                for k in ["all", d["format"], "first" if p == 0 else "second"]:
                    metrics[k]["base"].update(a)
                    metrics[k]["candidate"].update(b)
                    metrics[k]["effects"][label] += 1
                if delta:
                    changes.append(
                        dict(
                            seed=seed,
                            id=d["id"],
                            name=d["name"],
                            format=d["format"],
                            seat=p,
                            delta=delta,
                        )
                    )
    if "all" not in metrics:
        raise ValueError("no eligible decks")
    fx = metrics["all"]["effects"]
    pos = sum(n > 0 for n in by_list.values())
    neg = sum(n < 0 for n in by_list.values())
    return dict(
        metrics=metrics,
        excluded=sorted(excluded),
        changes=sorted(changes, key=lambda x: x["seed"]),
        deals=len(seen),
        lists=len(by_list),
        list_wins=pos,
        list_losses=neg,
        deal_sign_p=sign_test(fx["rescued"], fx["lost"]),
        list_sign_p=sign_test(pos, neg),
    )


def report(pool, base, new, paths):
    data = json.loads(pool.read_bytes())
    rounds = []
    workers = set()
    for path in paths:
        rows = list(map(json.loads, path.read_text().splitlines()))
        reference = json.loads(path.with_suffix(".report.json").read_bytes())
        hashes = reference["hashes"]
        for key, p in [("manifest", pool), ("baseline", base), ("candidate", new)]:
            if digest(p) != hashes[key]:
                raise ValueError("mismatched models or deck lists")
        workers.add(hashes["binary"])
        if audit(data, rows, hashes, reference["round"], "ramp") != reference:
            raise ValueError("inconsistent arena log")
        rounds.append(rows)
    if len(workers) != 1:
        raise ValueError("cannot pool different native binaries")
    return summarize(data, rounds)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    for name in ("pool", "base", "new"):
        p.add_argument(name, type=Path)
    p.add_argument("logs", nargs="+", type=Path)
    args = p.parse_args()
    print(
        json.dumps(
            report(args.pool, args.base, args.new, args.logs), indent=2, sort_keys=True
        )
    )
