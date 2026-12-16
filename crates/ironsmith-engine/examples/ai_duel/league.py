"""Repeat expert iteration with frozen training opponents and paired promotion tests."""

import argparse
from collections import Counter
from math import comb
from pathlib import Path
import json
import subprocess
import sys
from roadmap import matchups

ROOT = Path(__file__).resolve().parent


def gate(path, manifest, pairs, deals, offset):
    scheduled = {
        (tuple(pair), 24000000 + 100000 * offset + i * 100 + j, seat)
        for i, pair in selected(manifest, pairs, offset)
        for j in range(deals)
        for seat in (0, 1)
    }
    results = {}
    for row in map(json.loads, path.read_text().splitlines()):
        key = (tuple(row["pair"]), row["seed"], row["seat"])
        if row["mode"] != "tournament" or key not in scheduled or key in results:
            raise ValueError("unexpected or duplicate tournament game")
        if row["error"]:
            continue
        results[key] = (
            0.5 if row["winner"] is None else int(row["winner"] == row["seat"])
        )
    points = []
    for pair, seed, seat in sorted(scheduled):
        if seat == 0 and all((pair, seed, s) in results for s in (0, 1)):
            points.append(sum(results[pair, seed, s] for s in (0, 1)))
    ahead = sum(x > 1 for x in points)
    behind = sum(x < 1 for x in points)
    n = ahead + behind
    p = sum(comb(n, i) for i in range(ahead, n + 1)) / 2**n
    complete = len(results) == len(scheduled)
    return dict(
        complete=complete,
        scheduled=len(scheduled),
        paired_games=2 * len(points),
        points=sum(points),
        ahead=ahead,
        behind=behind,
        sign_p=p,
        promote=complete and sum(points) > len(points) and p < 0.05,
    )


def selected(manifest, pairs, offset):
    counts = Counter()
    for i, pair in matchups(manifest, "test", offset):
        fmt = manifest["decks"][pair[0]]["format"]
        if counts[fmt] < pairs:
            counts[fmt] += 1
            yield i, pair


def variant(source, dest, version, sims):
    obj = json.loads(source.read_text())
    obj["planner"].update(version=version, simulations=sims)
    with dest.open("x") as out:
        json.dump(obj, out, allow_nan=False, separators=(",", ":"))


def specialist(source, dest, style):
    """Bias a frozen priority scorer for training opponents only."""
    obj = json.loads(source.read_text())
    obj.pop("planner", None)
    head = obj["card_priority"]
    if style == "aggro":
        features = {
            "type.creature": 1.0,
            "static.Haste": 1.0,
            "spell.DealDamageEffect": 1.0,
        }
    elif style == "control":
        features = {
            "spell.DrawCardsEffect": 1.0,
            "spell.DestroyEffect": 1.0,
            "spell.ExileEffect": 1.0,
        }
    else:
        raise ValueError("unknown opponent style")
    # Reallocate the least influential hidden unit to a positive cast bonus.
    i = min(range(len(head["output"])), key=lambda i: abs(head["output"][i]))
    bonus = [0.0] * 28 + [features.get(k, 0.0) for k in head["columns"]]
    if not any(bonus):
        raise ValueError("model lacks specialist features")
    head["input"][i] = bonus
    head["bias"][i] = 0.0
    head["output"][i] = 2.0
    limit = head.get("input_limit", float("inf"))
    for check in head["checks"]:
        x = [max(-limit, min(limit, x)) for x in check[0]]
        check[1] = sum(
            max(0.0, b + sum(w * v for w, v in zip(row, x))) * scale
            for row, b, scale in zip(head["input"], head["bias"], head["output"])
        )
    with dest.open("x") as out:
        json.dump(obj, out, allow_nan=False, separators=(",", ":"))


def run(script, *args):
    subprocess.run(
        [sys.executable, "-B", str(ROOT / script), *map(str, args)], check=True
    )


def iterate(args):
    manifest = json.loads(args.decks.read_text())
    args.out.mkdir(exist_ok=False, parents=True)
    teacher = args.teacher
    incumbent = args.champion
    opponents = [incumbent, *args.population]
    if args.specialists:
        for style in ("aggro", "control"):
            dest = args.out / f"{style}.json"
            specialist(args.champion, dest, style)
            opponents.append(dest)
    data = list(args.history)
    for step in range(args.rounds):
        k = step + args.start
        challenger = args.out / f"student-{k}.json"
        trial = args.out / f"arena-{k}.jsonl"
        opponent = opponents[step % len(opponents)] if opponents else incumbent
        lessons = args.out / f"selfplay-{k}.jsonl"
        game_args = [
            "--workers",
            args.workers,
            "--pairs",
            args.pairs,
            "--round",
            k,
            "--deals",
            args.deals,
        ]
        run(
            "roadmap.py",
            "positions",
            args.binary,
            args.decks,
            opponent,
            teacher,
            lessons,
            *game_args,
        )
        if not any(
            not r["error"] and any("visits" in c for c in r["choices"])
            for r in map(json.loads, lessons.read_text().splitlines())
        ):
            raise ValueError("teacher produced no completed search targets")
        data.append(lessons)
        run(
            "train_roadmap.py",
            args.champion,
            challenger,
            *data,
            "--version",
            args.version,
            "--simulations",
            args.simulations,
        )
        run(
            "roadmap.py",
            "tournament",
            args.binary,
            args.decks,
            incumbent,
            challenger,
            trial,
            *game_args,
        )
        result = gate(trial, manifest, args.pairs, args.deals, k)
        result.update(
            teacher=str(teacher),
            incumbent=str(incumbent),
            opponent=str(opponent),
            challenger=str(challenger),
        )
        (args.out / f"report-{k}.json").write_text(json.dumps(result, indent=2))
        print(result, flush=True)
        if result["promote"]:
            opponents.append(incumbent)
            incumbent = challenger
            teacher = args.out / f"teacher-{k}.json"
            variant(challenger, teacher, args.version, args.teacher_simulations)
    (args.out / "champion.txt").write_text(str(incumbent.resolve()) + "\n")


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    for name in ("binary", "decks", "champion", "teacher", "out"):
        p.add_argument(name, type=Path)
    p.add_argument("--specialists", action="store_true")
    p.add_argument("--population", nargs="+", type=Path, default=[])
    p.add_argument("--history", nargs="+", type=Path, default=[])
    for k, v in dict(
        start=3,
        rounds=2,
        pairs=2,
        deals=2,
        workers=3,
        version=24,
        simulations=0,
        teacher_simulations=16,
    ).items():
        p.add_argument("--" + k, type=int, default=v)
    iterate(p.parse_args())
