"""Local human matches. This module never converts AI games into human evidence."""

from collections import defaultdict, Counter
from pathlib import Path
import argparse, csv, json, math, random
from outcome_games import digest
from strategy_pool import RULES, identity

FIELDS = [
    "slot",
    "participant",
    "strategy",
    "format",
    "ai_deck",
    "human_deck",
    "first",
    "checkpoint_sha256",
    "pool_sha256",
]
RECORD = ["result", "verified_player", "evidence"]


def assignments(data, model, pool, players, seed, paired=False):
    if players < 2 or players % 2:
        raise ValueError("use an even number of participants")
    decks = data["decks"]
    if len(set(map(identity, decks))) != len(decks) or any(
        d["split"] != "test" for d in decks
    ):
        raise ValueError("expected disjoint held-out lists")
    ids = defaultdict(list)
    for i, d in enumerate(decks):
        ids[d["style"]].append(i)
    if set(ids) != set(RULES):
        raise ValueError("missing strategy")
    rng = random.Random(seed)
    tasks = []
    for style in sorted(ids):
        group = ids[style][:]
        rng.shuffle(group)
        if paired:
            pairs = [
                (decks[i], decks[j])
                for i in group
                for j in group
                if i < j and decks[i]["format"] == decks[j]["format"]
            ]
            if not pairs:
                raise ValueError(f"need two different {style} decks in one format")
            rng.shuffle(pairs)
        for participant in range(players):
            if paired:
                # Two independent participants exchange the AI and human decks.
                # Keep the starting deck fixed across the two games.
                if participant % 2 == 0:
                    ai, other = rng.sample(pairs[(participant // 2) % len(pairs)], 2)
                else:
                    ai, other = other, ai
            else:
                ai = decks[group[participant % len(group)]]
                possible = [
                    d
                    for d in decks
                    if d["format"] == ai["format"] and d["style"] != style
                ]
                if not possible:
                    raise ValueError("no contrasting opponent")
                other = rng.choice(possible)
            tasks.append(
                dict(
                    slot=f"{participant+1:04}-{style}",
                    participant=f"P{participant+1:04}",
                    strategy=style,
                    format=ai["format"],
                    ai_deck=ai["id"],
                    human_deck=other["id"],
                    first=(
                        "human"
                        if (participant + list(RULES).index(style)) % 2
                        else "ai"
                    ),
                    checkpoint_sha256=model,
                    pool_sha256=pool,
                )
            )
    rng.shuffle(tasks)
    return sorted(tasks, key=lambda r: r["participant"])


def make(args):
    data = json.loads(args.manifest.read_bytes())
    tasks = assignments(
        data,
        digest(args.checkpoint),
        digest(args.manifest),
        args.players,
        args.seed,
        args.paired,
    )
    if len({d["id"] for d in data["decks"]}) != len(data["decks"]):
        raise ValueError("duplicate catalog identifier")
    args.folder.mkdir()
    (args.folder / "evidence").mkdir()
    (args.folder / "lists").mkdir()
    with (args.folder / "matches.csv").open("x", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=FIELDS + RECORD)
        writer.writeheader()
        writer.writerows(tasks)
    (args.folder / "plan.json").write_text(
        json.dumps(
            dict(
                seed=args.seed,
                paired=args.paired,
                players=args.players,
                cohort=args.cohort,
                checkpoint=digest(args.checkpoint),
                pool=digest(args.manifest),
            ),
            indent=2,
        )
    )
    group = {d["id"]: d for d in data["decks"]}
    with (args.folder / "decks.csv").open("x", newline="") as f:
        writer = csv.writer(f)
        writer.writerow(["id", "format", "name", "strategy"])
        for i, d in sorted(group.items()):
            writer.writerow([i, d["format"], d["name"], d["style"]])
    for deck_id in {row[k] for row in tasks for k in ("ai_deck", "human_deck")}:
        if not deck_id or Path(deck_id).name != deck_id:
            raise ValueError("invalid deck identifier")
        entry = group[deck_id]
        (args.folder / "lists" / (deck_id + ".txt")).write_text(
            "\n".join(f"{n} {name}" for name, n in sorted(entry["main"].items())) + "\n"
        )


def evidence_hash(folder, relative):
    root = (folder / "evidence").resolve()
    path = (root / relative).resolve()
    if not path.is_relative_to(root) or not path.is_file() or not path.stat().st_size:
        raise ValueError("provide a nonempty local match record")
    return digest(path)


def audit(rows, tasks, folder):
    pending = {r["slot"]: r for r in tasks}
    scores = defaultdict(Counter)
    seen = set()
    for row in rows:
        expected = pending.pop(row["slot"], None)
        if expected is None or any(row.get(k) != expected[k] for k in FIELDS):
            raise ValueError("schedule or checkpoint mismatch")
        counts = scores[expected["strategy"]]
        counts["scheduled"] += 1
        if not row["result"]:
            counts["unplayed"] += 1
            continue
        if (
            row["result"] not in ("ai", "human", "draw", "engine_error")
            or row["verified_player"] != "yes"
        ):
            raise ValueError("expected a confirmed human opponent and valid result")
        key = evidence_hash(folder, row["evidence"])
        if key in seen:
            raise ValueError("duplicated evidence")
        seen.add(key)
        counts[row["result"]] += 1
    if pending:
        raise ValueError("partial score sheet")
    for c in scores.values():
        n = c["ai"] + c["human"] + c["draw"]
        c["completed"] = n
        if n:
            c["score"] = (c["ai"] + c["draw"] * 0.5) / n
            # Simultaneous one-sided 95% Hoeffding bounds. Within a style,
            # require one independently recruited player per observation.
            c["lower_bound"] = max(
                0.0, c["score"] - math.sqrt(math.log(len(scores) / 0.05) / (2 * n))
            )
    complete = all(c["scheduled"] == c["completed"] for c in scores.values()) and set(
        scores
    ) == set(RULES)
    return dict(
        strategies=dict(scores),
        complete=complete,
        all_lower_bounds_at_least_half=complete
        and all(c["lower_bound"] >= 0.5 for c in scores.values()),
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("mode", choices=["prepare", "report"])
    for k in ("manifest", "checkpoint", "folder"):
        p.add_argument(k, type=Path)
    p.add_argument("--players", type=int, default=24)
    p.add_argument("--seed", type=int, default=26019)
    p.add_argument("--cohort", default="regular local tournament players")
    p.add_argument(
        "--paired",
        action="store_true",
        help="balance deck strength within each strategy",
    )
    args = p.parse_args()
    if args.mode == "prepare":
        make(args)
    else:
        plan = json.loads((args.folder / "plan.json").read_bytes())
        if plan["checkpoint"] != digest(args.checkpoint) or plan["pool"] != digest(
            args.manifest
        ):
            raise ValueError("changed files")
        schedule = assignments(
            json.loads(args.manifest.read_bytes()),
            plan["checkpoint"],
            plan["pool"],
            plan["players"],
            plan["seed"],
            plan.get("paired", False),
        )
        with (args.folder / "matches.csv").open() as f:
            print(
                json.dumps(
                    dict(
                        plan=plan,
                        results=audit(csv.DictReader(f), schedule, args.folder),
                    ),
                    indent=2,
                )
            )
