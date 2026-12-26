"""Unrated, fixed, seat-swapped cross-engine comparisons and paired uncertainty."""
import argparse
import csv
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import hashlib
import itertools
import json
import os
from math import comb
from pathlib import Path
import random
import subprocess

KERNEL = ("uniform", "heuristic", "oh2-r2s1-b512", "oh2-r2s1-b512-argmax",
          "chains-a-c4-u1048576", "basilisk-3", "basilisk-4")
IRON = ("guide-long", "v115", "forge", "forge-cautious", "forge-reckless", "forge-experimental")


def digest(path):
    with Path(path).open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def schedule(size, first, rounds):
    # Deal both orders on every matchup including mirrors. The IronSmith
    # fixture uses the seed's low bit to swap decks, so use even seeds.
    for r in range(rounds):
        pairs = list(itertools.product(range(size), repeat=2))
        random.Random(first + r).shuffle(pairs)
        for i, pair in enumerate(pairs):
            yield first + 2 * (r * len(pairs) + i), list(pair)


def panel_schedule(decks, first, rounds, mirrors=0):
    """Every mainboard plays one random opponent in its format per round."""
    groups = {}
    for i, deck in enumerate(decks):
        groups.setdefault(deck["format"], []).append(i)
    if mirrors < 0 or any(mirrors > len(v) or (len(v) - mirrors) % 2 for v in groups.values()):
        raise ValueError("need an even number of remaining decks per format after mirrors")
    for r in range(rounds):
        rng = random.Random(first + r)
        pairs = []
        for name in sorted(groups):
            indices = groups[name].copy()
            rng.shuffle(indices)
            pairs.extend((i, i) for i in indices[:mirrors])
            rest = indices[mirrors:]
            pairs.extend(zip(rest[::2], rest[1::2]))
        rng.shuffle(pairs)
        for i, pair in enumerate(pairs):
            yield first + 2 * (r * len(pairs) + i), list(pair)


def run(args):
    native = bool(args.pool)
    if native != bool(args.v115) or args.first % 2:
        raise ValueError("supply both --pool and --v115 for IronSmith and an even starting seed")
    pool = json.loads(args.pool.read_bytes())["decks"] if native else None
    n = len(pool) if native else 8
    player = getattr(args, "player", "ace")
    weights = {}
    pilot = getattr(args, "candidate_pilot", None)
    if pilot is not None:
        if not native or player != "ironsmith":
            raise ValueError("candidate pilot requires native --player ironsmith")
        weights["pilot"] = digest(pilot)
        player = "ironsmith-trial"
    for option in ("value", "reader", "cardvalue", "blend", "retention"):
        path = getattr(args, f"candidate_{option}", None)
        if path is not None:
            if not native or getattr(args, "player", None) != "ironsmith" or "," in str(path):
                raise ValueError("candidate checkpoints require native --player ironsmith and comma-free paths")
            weights[option] = digest(path)
            player += ("," if ":" in player else ":") + f"{option}={path.resolve()}"
    iron = player.split(":")[0] in ("ironsmith", "ironsmith-trial")
    if (player == "basilisk" or iron) and not native:
        raise ValueError("basilisk requires the IronSmith arena")
    if iron:
        allowed = ("ironsmith:attachments=0,strategy=0,proactive=0,responses=0,opening=0",
                   "ironsmith:attachments=0", "basilisk", "ace", *IRON)
        if weights:
            allowed = ("ironsmith", *allowed)
        defaults = ("ironsmith",) if weights else ("basilisk",)
    elif player == "basilisk":
        allowed = (*IRON, "ace")
        defaults = ("guide-long", "ace")
    else:
        allowed = defaults = IRON if native else KERNEL
    manual = getattr(args, "manual", None)
    if manual is not None:
        if (not 0 <= manual < 512 or not iron or not native
                or set(weights) - {"pilot", "cardvalue"} or args.opponents or not args.london):
            raise ValueError("manual runs require IronSmith with shared guide and reader, native decks and London")
        folder = Path(__file__).resolve().parent
        shared = dict(value=folder/"diverse-deep.bin", reader=folder/"diverse-reader.bin",
                      cardvalue=folder.parents[3]/"ironsmith-duel-ai/card-value.json")
        player += ("," if ":" in player else ":") + f"manual={manual}"
        if getattr(args, "reader_fallback", None) is not None:
            if not 0 <= args.reader_fallback <= 100:
                raise ValueError("reader confidence must be a percentage")
            player += f",mode=5,conf={args.reader_fallback}"
        allowed = defaults = ("ironsmith",)
    elif getattr(args, "reader_fallback", None) is not None:
        raise ValueError("fallback experiment requires --manual")
    opponents = args.opponents or defaults
    if (n < 1 or args.rounds < 1 or args.workers < 1 or args.timeout < 1
            or (args.limit is not None and args.limit < 1) or args.first < 0):
        raise ValueError("need a nonnegative seed and positive schedule sizes")
    if len(set(opponents)) != len(opponents) or not set(opponents) <= set(allowed):
        raise ValueError("duplicate or unknown opponent")
    mirrors = getattr(args, "mirrors_per_format", 0)
    if mirrors and not getattr(args, "panel", False):
        raise ValueError("--mirrors-per-format requires --panel")
    london = getattr(args, "london", False)
    if london and (not native or any(bot.startswith("forge") for bot in opponents)):
        raise ValueError("--london requires two native network players")
    env = os.environ.copy()
    env.pop("IRONSMITH_LONDON", None)
    env.pop("IRONSMITH_MATCH_WEIGHTS", None)
    if manual is not None:
        env["IRONSMITH_MATCH_WEIGHTS"] = ",".join(f"{k}={v}" for k, v in shared.items())
    if london:
        env["IRONSMITH_LONDON"] = "1"
    if getattr(args, "panel", False):
        if not native:
            raise ValueError("--panel requires an IronSmith deck pool")
        deals = panel_schedule(pool, args.first, args.rounds, mirrors)
    else:
        deals = schedule(n, args.first, args.rounds)
    schedule_rows = [[seed, pair] for seed, pair in deals]
    if args.limit:
        schedule_rows = schedule_rows[:args.limit]
    args.out.mkdir(parents=True, exist_ok=True)
    manifest = dict(engine="ironsmith" if native else "mtg-kernel", binary=digest(args.binary),
                    opponents=list(opponents), schedule=schedule_rows, timeout=args.timeout)
    if manual is not None:
        manifest["shared_weights"] = {k: digest(v) for k, v in shared.items()}
    if weights:
        manifest.update(candidate_weights=weights)
    if london:
        manifest.update(london=True)
    if player != "ace":
        manifest.update(player=player)
    if native:
        manifest.update(pool=digest(args.pool), model=digest(args.v115), decks=[d["name"] for d in pool])
    path = args.out / "schedule.json"
    if path.exists() and json.loads(path.read_text()) != manifest:
        raise ValueError("inputs changed, start a new directory")
    if not path.exists():
        path.write_text(json.dumps(manifest, indent=1) + "\n")

    def command(pair):
        cmd = [str(args.binary.resolve())]
        if native:
            cmd += ["head-to-head", str(args.pool.resolve()), *map(str, pair), str(args.v115.resolve())]
            if pilot is not None:
                cmd.append(str(pilot.resolve()))
        return cmd

    if args.retry_timeouts:
        if args.retry_timeouts <= 0 or not native:
            raise ValueError("supply a positive retry time for IronSmith")
        retry = args.out / "retry"
        retry.mkdir(exist_ok=True)

        def extend(task):
            bot, seed, pair = task
            path = args.out / f"{bot}-{seed}.json"
            if not path.exists():
                return
            games = json.loads(path.read_text())
            if any(g.get("error") and g["error"] != "runner timeout" for g in games):
                return
            for i, game in enumerate(games):
                dest = retry / f"{bot}-{seed}-{i}.json"
                if game.get("error") != "runner timeout" or dest.exists():
                    continue
                players = [player, bot] if i == 0 else [bot, player]
                try:
                    rerun = subprocess.run(command(pair), env=env, input=json.dumps([seed, players]) + "\n",
                                           check=True, capture_output=True, text=True,
                                           timeout=args.retry_timeouts)
                    result = json.loads(rerun.stdout)
                except subprocess.TimeoutExpired:
                    result = game
                if (result["seed"], result["pair"], result["bots"]) != (seed, pair, players):
                    raise ValueError("wrong retry identity")
                result["retry_seconds"] = args.retry_timeouts
                tmp = dest.with_suffix(".tmp")
                tmp.write_text(json.dumps(result) + "\n")
                tmp.replace(dest)
                print(bot, seed, i, result.get("error") or result["winner"], flush=True)

        with ThreadPoolExecutor(args.workers) as executor:
            list(executor.map(extend, [(bot, seed, pair) for seed, pair in schedule_rows
                                       for bot in opponents]))
        report(args.out, args.export)
        return

    def play(task):
        opponent, batch = task
        requests = []
        for seed, pair in batch:
            if (args.out / f"{opponent}-{seed}.json").exists():
                continue
            for players in [[player, opponent], [opponent, player]]:
                requests.append((seed, pair, players))
        if not requests:
            return
        cmd = command(requests[0][1])
        inputs = [json.dumps([s, b] if native else [s, p, b, False]) for s, p, b in requests]
        try:
            proc = subprocess.run(cmd, env=env, input="\n".join(inputs) + "\n", text=True,
                                  capture_output=True, timeout=args.timeout * len(inputs))
            lines = proc.stdout.splitlines()
            error = f"exit {proc.returncode} {proc.stderr[-400:]}"
        except subprocess.TimeoutExpired as exc:
            lines = (exc.stdout or b"").decode().splitlines()
            error = "runner timeout"
        for i in range(0, len(requests), 2):
            rows = []
            for j in (i, i+1):
                s, p, b = requests[j]
                row = json.loads(lines[j]) if j < len(lines) else dict(seed=s, pair=p, bots=b, error=error)
                if (row["seed"], row["pair"], row["bots"]) != requests[j]:
                    raise ValueError("wrong result identity")
                rows.append(row)
            dest = args.out / f"{opponent}-{s}.json"
            tmp = dest.with_suffix(".tmp")
            tmp.write_text(json.dumps(rows) + "\n")
            tmp.replace(dest)
            print(opponent, s, [row.get("error") or row["winner"] for row in rows], flush=True)

    width = 1 if native else 8
    tasks = [(opp, schedule_rows[i:i+width]) for i in range(0, len(schedule_rows), width)
             for opp in opponents]
    with ThreadPoolExecutor(args.workers) as executor:
        list(executor.map(play, tasks))
    report(args.out, args.export)


def summarize(rows):
    results = Counter()
    scores = []
    for pair in rows:
        if any(game.get("error") for game in pair):
            results["excluded_pairs"] += 1
            continue
        points = 0
        for seat, game in enumerate(pair):
            if game["winner"] not in (None, 0, 1):
                raise ValueError("invalid winner")
            if game["winner"] is None:
                results["draws"] += 1
                points += .5
            elif game["winner"] == seat:
                results["wins"] += 1
                points += 1
            else:
                results["losses"] += 1
        scores.append(points / 2)
    if scores:
        # Only pairs won or lost on points distinguish the policies.
        wins = sum(x > .5 for x in scores)
        losses = sum(x < .5 for x in scores)
        n = wins + losses
        results["pairs_won_tied_lost"] = [wins, len(scores) - n, losses]
        tail = sum(comb(n, i) for i in range(min(wins, losses) + 1))
        results["sign_test_two_sided"] = min(1., 2 * tail / (1 << n))
        rng = random.Random(29)
        boot = sorted(sum(rng.choices(scores, k=len(scores))) / len(scores) for _ in range(4000))
        results["score"] = sum(scores) / len(scores)
        if len(set(scores)) > 1:
            results["paired_bootstrap_95"] = [boot[100], boot[3899]]
    return dict(results)


def audit(path):
    """Score the compact results without engine binaries or checkpoints."""
    with path.open(newline="") as src:
        reader = csv.reader(src, delimiter="\t")
        keys = next(reader)
        if keys[:3] != ["seed", "deck0", "deck1"] or len(keys) < 4 or len(set(keys)) != len(keys):
            raise ValueError("invalid header")
        seen, data = set(), {bot: [] for bot in keys[3:]}
        for row in reader:
            if len(row) != len(keys) or int(row[0]) in seen:
                raise ValueError(row)
            seen.add(int(row[0]))
            for bot, code in zip(data, row[3:]):
                if code == "--":
                    continue
                if len(code) != 2 or any(c not in "01DTE" for c in code):
                    raise ValueError(row)
                data[bot].append([dict(error=c in "TE", winner=int(c) if c in "01" else None)
                                  for c in code])
        for bot, pairs in data.items():
            print(bot, len(pairs), "/", len(seen), summarize(pairs))


def report(out, export=None):
    manifest = json.loads((out / "schedule.json").read_text())
    player = manifest.get("player", "ace")
    codes = {seed: [seed, *pair] for seed, pair in manifest["schedule"]}
    for bot in manifest["opponents"]:
        pairs = []
        for seed, pair in manifest["schedule"]:
            path = out / f"{bot}-{seed}.json"
            if path.exists():
                games = json.loads(path.read_text())
                for i, game in enumerate(games):
                    replay = out / "retry" / f"{bot}-{seed}-{i}.json"
                    if game.get("error") == "runner timeout" and replay.exists():
                        games[i] = json.loads(replay.read_text())
                if len(games) != 2 or any((g["seed"], g["pair"], g["bots"]) !=
                                          (seed, pair, [player, bot] if i == 0 else [bot, player]) for i, g in enumerate(games)):
                    raise ValueError(path)
                pairs.append(games)
                def code(game):
                    if game.get("error"):
                        return "T" if game["error"] == "runner timeout" else "E"
                    return "D" if game["winner"] is None else str(game["winner"])
                codes[seed].append("".join(code(g) for g in games))
            else:
                codes[seed].append("--")
        print(bot, len(pairs), "/", len(manifest["schedule"]), summarize(pairs))
    if export:
        with export.open("w", newline="") as dest:
            writer = csv.writer(dest, delimiter="\t", lineterminator="\n")
            writer.writerow(["seed", "deck0", "deck1", *manifest["opponents"]])
            writer.writerows(codes.values())


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("out", type=Path)
    p.add_argument("--binary", type=Path)
    p.add_argument("--retry-timeouts", type=int, metavar="SECONDS",
                   help="retry only timed-out IronSmith games on the original schedule")
    p.add_argument("--export", type=Path, help="write one TSV row per deal")
    p.add_argument("--pool", type=Path)
    p.add_argument("--panel", action="store_true", help="pair all mainboards within format")
    p.add_argument("--v115", type=Path)
    p.add_argument("--first", type=int, default=4862000)
    p.add_argument("--rounds", type=int, default=1)
    p.add_argument("--workers", type=int, default=2)
    p.add_argument("--limit", type=int)
    p.add_argument("--timeout", type=int, default=180)
    p.add_argument("--london", action="store_true", help="apply both network pilots' mulligan policies")
    p.add_argument("--mirrors-per-format", type=int, default=0,
                   help="play this many randomly chosen lists against themselves in each format")
    p.add_argument("--reader-fallback", type=int, help="reader confidence on unscored choices")
    p.add_argument("--manual", type=int, metavar="FLAGS", help="manual tuning flags vs frozen six-format UI")
    p.add_argument("--candidate-pilot", type=Path, help="replace only the candidate direct pilot")
    p.add_argument("--candidate-retention", type=Path, help="estimate opposing hand composition for the candidate")
    p.add_argument("--candidate-blend", type=Path, help="load a contextual blend for the candidate only")
    p.add_argument("--candidate-cardvalue", type=Path, help="load card values for the candidate only")
    p.add_argument("--candidate-value", type=Path, help="load value heads for the candidate only")
    p.add_argument("--candidate-reader", type=Path, help="load a move reader for the candidate only")
    p.add_argument("--player", choices=("ace", "basilisk", "ironsmith",
                   "ironsmith:strategy=0,proactive=0,responses=0,opening=0",
                   "ironsmith:strategy=1,proactive=1,responses=0,opening=0",
                   "ironsmith:strategy=1,proactive=1,responses=1",
                   "ironsmith:strategy=1,proactive=1,responses=1,opening=1"), default="ace")
    p.add_argument("--opponents", nargs="+")
    args = p.parse_args()
    if args.retry_timeouts is not None and (not args.binary or args.retry_timeouts <= 0):
        p.error("--retry-timeouts requires a binary and a positive number of seconds")
    if args.binary:
        run(args)
    elif args.out.is_file() and not args.export:
        audit(args.out)
    else:
        report(args.out, args.export)
