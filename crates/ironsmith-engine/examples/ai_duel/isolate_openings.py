"""Isolate v26 policy and opening changes on the exact same set of shuffles."""

import argparse, json, subprocess
from pathlib import Path
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from outcome_games import digest
from strategy_bench import audit, hashes, points


def replay(args, r, g):
    seat = g["seat"]
    count = g["events"][seat].get("mulligans", 0)
    # No redraw means that the opening-only checkpoint and v25 play the
    # same game. Reproduce the discarded hand whenever the new policy redraws.
    control = r["games"][0]
    if count:
        cmd = [
            args.binary.resolve(),
            "tournament",
            args.manifest,
            *map(str, r["pair"]),
            args.baseline,
            args.opening,
        ]
        try:
            proc = subprocess.run(
                cmd,
                input=json.dumps([r["seed"], seat, 0]) + "\n",
                text=True,
                timeout=300,
                capture_output=True,
                check=True,
            )
            mid = json.loads(proc.stdout)
        except (ValueError, subprocess.SubprocessError) as e:
            return dict(seed=r["seed"], seat=seat, error=str(e))
        if (
            mid["seat"] != seat
            or mid["pair"] != r["pair"]
            or mid["seed"] != r["seed"]
            or mid["probe"] != 0
        ):
            raise ValueError("wrong control")
        if mid["error"]:
            return dict(seed=r["seed"], seat=seat, error=mid["error"])
        if mid["events"][seat].get("mulligans", 0) != count:
            raise ValueError("different redraw")
    else:
        mid = control
    before, after, final = [points(x["winner"], seat) for x in (control, mid, g)]
    if (after != final or mid["turn"] != g["turn"]) and not any(
        x["events"][seat].get("impact_attack", 0) for x in (mid, g)
    ):
        raise ValueError("unexplained outcome difference")
    return dict(
        seed=r["seed"],
        seat=seat,
        pair=r["pair"],
        mulligans=count,
        baseline=before,
        opening=after,
        final=final,
        old_attacks=mid["events"][seat].get("impact_attack", 0),
        new_attacks=g["events"][seat].get("impact_attack", 0),
        error=None,
    )


def compare(args):
    original, opening, new = [
        json.loads(p.read_bytes())
        for p in (args.baseline, args.opening, args.candidate)
    ]
    if opening != {
        **original,
        "opening": "london-v1",
        "outcome_version": 26,
    } or new != {**opening, "impact": new["impact"]}:
        raise ValueError("unexpected checkpoint differences")
    if any(
        m["impact"]["thresholds"][i] != 100 for m in (original, new) for i in (0, 2, 3)
    ):
        raise ValueError("expected attack-only heads")
    with args.games.open() as f:
        rows = list(map(json.loads, f))
    audit(json.loads(args.manifest.read_bytes()), rows, hashes(args), args.round)
    tasks = [(args, r, g) for r in rows if not r["error"] for g in r["games"][1:]]
    with ThreadPoolExecutor(args.workers) as pool, args.output.open("x") as out:
        records = []
        for result in pool.map(lambda job: replay(*job), tasks):
            print(json.dumps(result, separators=(",", ":")), file=out, flush=True)
            records.append(result)
    valid = [r for r in records if not r["error"]]
    stats = Counter()
    for r in valid:
        for name, left, right in [
            ("redraw", "baseline", "opening"),
            ("head", "opening", "final"),
        ]:
            diff = r[right] - r[left]
            stats[
                name + ("_gain" if diff > 0 else "_loss" if diff < 0 else "_same")
            ] += 1
        stats["redrawn_games"] += int(r["mulligans"] > 0)
        stats["old_attacks"] += r["old_attacks"]
        stats["new_attacks"] += r["new_attacks"]
    print(
        json.dumps(
            dict(
                hashes=dict(hashes(args), opening=digest(args.opening)),
                counts=stats,
                errors=[r for r in records if r["error"]],
            ),
            indent=2,
        )
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    for s in (
        "binary",
        "manifest",
        "baseline",
        "opening",
        "candidate",
        "games",
        "output",
    ):
        p.add_argument(s, type=Path)
    p.add_argument("--round", type=int, default=1)
    p.add_argument("--workers", type=int, default=3)
    compare(p.parse_args())
