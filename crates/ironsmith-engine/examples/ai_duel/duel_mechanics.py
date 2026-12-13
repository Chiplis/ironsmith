"""Pack the tactical scorer or summarize paired native arena runs."""
import argparse
from collections import Counter
import json
import math
from pathlib import Path
import statistics


def pack(base, specialist):
    policy = base["policy"] if base["schema"] == "ironsmith-duel-v2" else base
    if (policy["schema"] != "ironsmith-duel-spells-v3"
            or specialist["schema"] != "ironsmith-mechanics-v1"):
        raise ValueError("expected a spell policy and a mechanics checkpoint")
    return {**base, "mechanics": specialist}


def open_lists(base):
    """Use the frozen v9 student to value the public interaction scenarios."""
    combat = base.get("combat", {})
    if (base.get("schema") != "ironsmith-duel-spells-v3"
            or combat.get("lookahead") is not False
            or combat.get("student", {}).get("schema") != "ironsmith-projected-value-v1"
            or "interaction" in combat):
        raise ValueError("expected a v9 fast checkpoint")
    return {**base, "combat": {**combat, "interaction": "open-lists-v1"}}


def summarize(batches):
    """One statistical observation per deal, with both seats played."""
    events = {"candidate": Counter(), "opponent": Counter()}
    seats = [0, 0]
    wins = losses = draws = 0
    outcomes = {}
    mixed = batches[0]["mechanics"]["mixed_decks"]
    advanced = batches[0]["mechanics"].get("advanced_decks", False)
    extended = batches[0]["mechanics"].get("extended_decks", False)
    interactive = batches[0]["mechanics"].get("interactive_decks", False)
    lists = batches[0].get("starting_decks")
    if interactive and (not isinstance(lists, list) or len(lists) != 2
                        or any(not isinstance(d, dict) or any(type(n) is not int or n <= 0
                               for n in d.values()) or sum(d.values()) != 40 for d in lists)):
        raise ValueError("expected both 40-card starting lists")
    opponent = batches[0]["opponent"]
    for b in batches:
        detail = b["mechanics"]
        if (detail["mixed_decks"] != mixed or b["opponent"] != opponent
                or detail.get("advanced_decks", False) != advanced
                or detail.get("extended_decks", False) != extended
                or detail.get("interactive_decks", False) != interactive
                or b.get("starting_decks") != lists):
            raise ValueError("incompatible batches")
        scores = detail["pair_half_points"]
        if (len(scores) != b["pairs"] or not set(scores) <= set(range(5))
                or sum(scores) != 2 * b["wins"] + b["draws"]
                or b["wins"] + b["losses"] + b["draws"] != len(scores) * 2
                or sum(detail["wins_by_seat"]) != b["wins"]):
            raise ValueError("inconsistent paired outcomes")
        for seed, value in enumerate(scores, b["first_seed"]):
            if seed in outcomes:
                raise ValueError(f"repeated deal {seed}")
            outcomes[seed] = value
        for i in (0, 1):
            seats[i] += detail["wins_by_seat"][i]
        for role in events:
            events[role].update(detail[role])
        wins += b["wins"]
        losses += b["losses"]
        draws += b["draws"]
    scores = list(outcomes.values())
    n = len(scores)
    above = sum(x > 2 for x in scores)
    below = sum(x < 2 for x in scores)
    # Two-sided exact sign test. Equal pair scores provide no sign.
    m = above + below
    p = min(1, 2 * sum(math.comb(m, k) for k in range(min(above, below) + 1)) / 2**m)
    return dict(mixed_decks=mixed, advanced_decks=advanced, extended_decks=extended,
                interactive_decks=interactive, starting_decks=lists,
                opponent=Path(opponent).name, pairs=n, games=2 * n,
                wins=wins, losses=losses, draws=draws, win_rate=wins / (2 * n),
                score=statistics.mean(scores) / 4, wins_by_seat=seats,
                pairs_ahead_even_behind=[above, n - m, below], paired_sign_p=p,
                events=events, half_points_by_seed=dict(sorted(outcomes.items())))


def flight(training, challenge):
    from train_curriculum import signature, validate, winners
    seen = {signature(validate(json.loads(line))) for line in training}
    right = total = excluded = 0
    baseline = []
    for line in challenge:
        d = validate(json.loads(line))
        if d["lesson"] != "flying_reach" or d["pick"] not in range(len(d["rows"])):
            raise ValueError("expected native predictions for flying/reach")
        key = signature(d)
        if key in seen or len(winners(d)) == len(d["rows"]):
            excluded += 1
            continue
        seen.add(key)
        right += int(d["pick"] in winners(d))
        total += 1
        baseline.append(len(winners(d)) / len(d["rows"]))
    if not total:
        raise ValueError("no unique test menus")
    return {"flying_reach": dict(n=total, optimal=right / total, right=right, excluded=excluded,
                                 uniform=statistics.mean(baseline))}


def audit(games):
    """Compare native picks on the same public attack menus."""
    seen = set()
    menus = []
    for g in games:
        if g["schema"] != "ironsmith-attack-audit-v1" or g["seed"] in seen:
            raise ValueError("invalid or repeated audit game")
        seen.add(g["seed"])
        for m in g["menus"]:
            if (m["options"] < 2 or any(m[key] not in range(m["options"])
                    for key in ("fast", "control", "student", "search"))
                    or not 0 <= m["fast_ns"] <= min(m["search_ns"], m["student_ns"])):
                raise ValueError("invalid attack audit")
            menus.append(m)
    if not menus:
        raise ValueError("no attack decisions to compare")
    correct = {key: sum(m[key] == m["search"] for m in menus)
               for key in ("fast", "control", "student")}
    timings = {key: statistics.median(m[key + "_ns"] for m in menus) / 1000
               for key in ("fast", "student", "search")}
    return dict(games=len(seen), menus=len(menus), branches=sum(m["options"] for m in menus),
                matching_search=correct, median_us=timings)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    interactive = commands.add_parser("open-lists")
    interactive.add_argument("policy", type=Path)
    build = commands.add_parser("pack")
    build.add_argument("policy", type=Path)
    build.add_argument("specialist", type=Path)
    stats = commands.add_parser("report")
    stats.add_argument("batches", type=Path, nargs="+")
    timing = commands.add_parser("audit")
    timing.add_argument("logs", type=Path, nargs="+")
    air = commands.add_parser("flight")
    air.add_argument("training", type=Path)
    air.add_argument("challenge", type=Path)
    args = parser.parse_args()
    if args.command == "open-lists":
        print(json.dumps(open_lists(json.loads(args.policy.read_text())), allow_nan=False))
    elif args.command == "pack":
        print(json.dumps(pack(json.loads(args.policy.read_text()), json.loads(args.specialist.read_text()))))
    elif args.command == "audit":
        games = (json.loads(line) for p in args.logs for line in p.read_text().splitlines())
        print(json.dumps(audit(games), indent=2))
    elif args.command == "flight":
        with args.training.open() as training, args.challenge.open() as challenge:
            print(json.dumps(flight(training, challenge), indent=2))
    else:
        print(json.dumps(summarize([json.loads(p.read_text()) for p in args.batches]), indent=2))


if __name__ == "__main__":
    main()
