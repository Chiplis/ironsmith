"""Strategy-level paired arena. Each deck plays once on each side per round."""

import argparse, json, random, subprocess, time
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor, as_completed
from pathlib import Path
from outcome_games import digest
from strategy_pool import RULES, identity


def deck_at(pair, seed, seat):
    if seat not in (0, 1):
        raise ValueError("invalid player")
    return pair[seat ^ (seed & 1)]


def schedule(data, round_id, focus=None):
    if not 0 <= round_id < 1000:
        raise ValueError("invalid round")
    decks = data["decks"]
    groups = defaultdict(list)
    if len({identity(e) for e in decks}) != len(decks):
        raise ValueError("repeated deck")
    for i, d in enumerate(decks):
        if d["split"] != "test" or d["style"] not in RULES:
            raise ValueError("expected classified held-out decks")
        groups[d["format"]].append(i)
    if focus == "paired":
        from human_panel import assignments

        # Reproduce list order only. No participant records enter self-play.
        by_id = {deck["id"]: i for i, deck in enumerate(decks)}
        if len(by_id) != len(decks):
            raise ValueError("duplicate deck id")
        games = assignments(data, "", "", 24, 26019, paired=True)
        jobs = []
        for g in games:
            if g["first"] == "ai":
                jobs.append(
                    (
                        g["format"],
                        [by_id[g["ai_deck"]], by_id[g["human_deck"]]],
                        26000000 + 10000 * round_id + 2 * len(jobs),
                    )
                )
        return jobs
    rng = random.Random(26000 + round_id)
    jobs = []
    for fmt, indices in sorted(groups.items()):
        if len(indices) < 3:
            raise ValueError("need three lists per format")

        # One cyclic ordering gives every deck one game in each position.
        # Prefer two distinct opposing strategies across the two neighbors.
        def cost(order):
            styles = [decks[i]["style"] for i in order]
            return sum(
                5 * (s == styles[k - 1]) + (s == styles[k - 2])
                for k, s in enumerate(styles)
            )

        order = min((rng.sample(indices, len(indices)) for _ in range(400)), key=cost)
        for i, idx in enumerate(order):
            seed = 26000000 + round_id * 10000 + idx * 2
            jobs.append((fmt, [idx, order[i - 1]], seed))
    if focus:

        def wanted(i):
            if focus == "finishers":
                return bool(
                    {"Thassa's Oracle", "Seize the Storm"} & decks[i]["main"].keys()
                )
            return decks[i]["style"] == focus

        jobs = [(f, p, s) for f, p, s in jobs if any(wanted(i) for i in p)]
        if not jobs:
            raise ValueError("no decks in strategy")
    rng.shuffle(jobs)
    return jobs


def hashes(a):
    return {
        k: digest(getattr(a, k))
        for k in ("binary", "manifest", "baseline", "candidate")
    }


def execute(a):
    meta = hashes(a)
    data = json.loads(a.manifest.read_bytes())
    jobs = schedule(data, a.round, a.focus)

    def play(job):
        fmt, pair, seed = job
        out = dict(format=fmt, pair=pair, seed=seed, hashes=meta, games=[], error=None)
        cmd = [
            a.binary.resolve(),
            "tournament",
            a.manifest,
            *map(str, pair),
            a.baseline,
            a.candidate,
        ]
        # Seat 2 runs the baseline on both sides. Hold the shuffle fixed.
        req = "".join(json.dumps([seed, s, 0]) + "\n" for s in (2, 0, 1))
        start = time.monotonic()
        try:
            proc = subprocess.run(
                cmd,
                input=req,
                text=True,
                capture_output=True,
                timeout=a.timeout,
                check=True,
            )
            games = list(map(json.loads, proc.stdout.splitlines()))
            if [g["seat"] for g in games] != [2, 0, 1] or any(
                g["pair"] != pair or g["seed"] != seed or g["probe"] != 0 for g in games
            ):
                raise ValueError("wrong controller or deal")
            for g in games:
                out["games"].append(
                    {
                        k: g[k]
                        for k in [
                            "seat",
                            "winner",
                            "turn",
                            "error",
                            "events",
                            "discarded_plans",
                        ]
                    }
                )
            out["error"] = next((g["error"] for g in games if g["error"]), None)
        except (subprocess.SubprocessError, ValueError) as e:
            out["error"] = str(e)
        out["seconds"] = round(time.monotonic() - start, 3)
        return out

    with a.output.open("x") as f, ThreadPoolExecutor(a.workers) as pool:
        for future in as_completed([pool.submit(play, j) for j in jobs]):
            r = future.result()
            print(json.dumps(r, separators=(",", ":")), file=f, flush=True)
            print(r["format"], r["seed"], r["error"] or "ok", flush=True)


def points(w, p):
    if w not in (None, 0, 1):
        raise ValueError("invalid winner")
    return 0.5 if w is None else int(w == p)


def audit(data, rows, meta, round_id, focus=None):
    jobs = {s: (f, p) for f, p, s in schedule(data, round_id, focus)}
    counts = defaultdict(Counter)
    errors = []
    flips = []
    for r in rows:
        seed = r["seed"]
        if jobs.pop(seed, None) != (r["format"], r["pair"]) or r["hashes"] != meta:
            raise ValueError("invalid deal or file hashes")
        if r["error"]:
            errors.append([seed, r["error"]])
            continue
        games = r["games"]
        if [g["seat"] for g in games] != [2, 0, 1] or any(g["error"] for g in games):
            raise ValueError("incomplete control")
        control = games[0]
        for g in games[1:]:
            p = g["seat"]
            i = deck_at(r["pair"], seed, p)
            deck = data["decks"][i]
            score = points(g["winner"], p)
            baseline = points(control["winner"], p)
            diff = score - baseline
            e = g["events"][p]
            if diff:
                flips.append(
                    dict(
                        seed=seed,
                        seat=p,
                        deck=i,
                        strategy=deck["style"],
                        name=deck["name"],
                        format=r["format"],
                        delta=diff,
                        mulligans=e.get("mulligans", 0),
                    )
                )
            for key in [
                "overall",
                deck["style"],
                r["format"],
                "play" if p == 0 else "draw",
            ]:
                c = counts[key]
                c["games"] += 1
                c["points"] += score
                c["baseline_points"] += baseline
                c["win" if score == 1 else "loss" if score == 0 else "draw"] += 1
                c[
                    "gain" if diff > 0 else "regression" if diff < 0 else "unchanged"
                ] += 1
                c["redrawn"] += int(e.get("mulligans", 0) > 0)
                c["redraws"] += e.get("mulligans", 0)
                c["attack_changes"] += e.get("impact_attack", 0)
    if jobs:
        raise ValueError("missing scheduled deals")
    for c in counts.values():
        c["rate"] = c["points"] / c["games"]
        c["delta"] = (c["points"] - c["baseline_points"]) / c["games"]
    return dict(
        counts=dict(counts),
        flips=sorted(flips, key=lambda r: (r["seed"], r["seat"])),
        errors=sorted(errors),
        hashes=meta,
        round=round_id,
        focus=focus,
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("mode", choices=["play", "report"])
    for name in ["binary", "manifest", "baseline", "candidate", "output"]:
        p.add_argument(name, type=Path)
    p.add_argument("--round", type=int, default=0)
    p.add_argument("--workers", type=int, default=3)
    p.add_argument("--timeout", type=int, default=420)
    p.add_argument("--focus", choices=[*RULES, "finishers", "paired"])
    args = p.parse_args()
    if args.mode == "play":
        execute(args)
    else:
        with args.output.open() as f:
            print(
                json.dumps(
                    audit(
                        json.loads(args.manifest.read_bytes()),
                        map(json.loads, f),
                        hashes(args),
                        args.round,
                        args.focus,
                    ),
                    indent=2,
                )
            )
