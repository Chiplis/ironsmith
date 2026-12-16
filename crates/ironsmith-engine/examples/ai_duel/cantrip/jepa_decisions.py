"""Audit the v115 intervention player and list win-changing decisions."""

from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
import argparse
import csv
from hashlib import sha256
import json
from pathlib import Path
import numpy as np
from jepa_advantage import Challenger, points
from jepa_report import inspect_panel, read_json, paired, write_games
from jepa_features import digest, unpack, STACK, BATTLE
from jepa_intervene import MODE, trace
from search import Host
from evaluate import decks


def replay(deal, game, player):
    """Check both lines from a fresh process, including the model's first change."""
    h = Host(deal["file"], deal["pair"], "115", MODE)
    seat = game["candidate_seat"]
    try:
        rows, end = trace(h, deal["seed"])
        if end != deal["teacher"]:
            raise ValueError("teacher replay diverged")
        player.new_game()
        for i, r in enumerate(rows):
            if r["actor"] != seat:
                continue
            choice = player.decide(r)
            if choice != r["base"]:
                break
        else:
            raise ValueError("could not reproduce intervention")
        move = game["override"]
        if (
            move["observation"] != sha256(bytes.fromhex(r["x"])).hexdigest()
            or choice != move["choice"]
            or r["base"] != move["base"]
        ):
            raise ValueError("different decision")
        _, alt = trace(h, deal["seed"], rows, i, choice)
        if alt != game["end"]:
            raise ValueError("alternative replay diverged")
        d = unpack([bytes.fromhex(r["x"])])

        def visible(zone):
            return [
                dict(
                    card=player.names[card],
                    controller={1: "self", 2: "opponent"}.get(cat[2], "unknown"),
                )
                for kind, cat, card in zip(
                    d["kind"][0], d["cats"][0], d["card"][0], strict=True
                )
                if kind == 3 and cat[0] == zone
            ]

        return dict(
            prompt_index=i,
            public_stack=visible(STACK),
            battlefield=visible(BATTLE),
            teacher=end,
            alternative=alt,
            decision=move,
            decks=[decks(deal["file"])[j]["name"] for j in deal["pair"]],
        )
    finally:
        h.close()


def changes(folder, cfg, threshold):
    counts = defaultdict(Counter)
    records = []
    for i in range(cfg["count"]):
        deal = read_json(folder / f"{i:03}.json")
        if any(g["error"] is not None for g in deal["games"]):
            continue
        teacher = deal["teacher"]["winner"]
        for seat, g in enumerate(deal["games"]):
            change = g["override"]
            delta = points(g["winner"], seat) - points(teacher, seat)
            if not change:
                if delta:
                    raise ValueError("result changed without an override")
                continue
            if change["estimated_gain"] < threshold:
                raise ValueError("insufficient predicted advantage")
            sign = "help" if delta > 0 else "harm" if delta < 0 else "same"
            for name in ("all", change["ask"]):
                counts[name][sign] += 1
                counts[name]["net"] += delta
            records.append(
                dict(
                    panel=folder.name,
                    match=i,
                    format=deal["format"],
                    file=deal["file"],
                    deck0=deal["pair"][0],
                    deck1=deal["pair"][1],
                    seed=deal["seed"],
                    seat=seat,
                    teacher_winner=teacher,
                    winner=g["winner"],
                    gain=delta,
                    **change,
                )
            )
    return dict(counts), records


def audit(root, replay_changes=False):
    meta = read_json(root / "fit/metrics.json")
    policy = root / "fit/policy.adv"
    sha = digest(policy)
    if meta["sha256"] != sha:
        raise ValueError("changed gate")
    results = {}
    scores = {}
    moves = []
    for name, seed in [("fresh", 131300000), ("matched", 129500000)]:
        cfg, stats, s = inspect_panel(root / name)
        if (
            cfg["group"] != "unused"
            or cfg["count"] != 59
            or cfg["seed"] != seed
            or cfg["rival"] != "v115.json"
            or cfg["checksums"][cfg["candidate"]] != sha
            or cfg["adapter"] != MODE
            or cfg["search"]
            or cfg.get("rival_search")
            or cfg.get("lookahead")
        ):
            raise ValueError("wrong comparison")
        counts, lines = changes(root / name, cfg, meta["threshold"])
        if not np.isclose(sum(r["gain"] for r in lines), np.nansum(2 * s - 1)) or len(
            lines
        ) != stats["candidate_stats"].get("changed", 0):
            raise ValueError("outcome accounting")
        stats["changes"] = counts
        moves.extend(lines)
        results[name] = stats
        scores[name] = s
    report = dict(
        policy=sha,
        threshold=meta["threshold"],
        panels=results,
        combined=paired(scores["fresh"], scores["matched"]),
    )
    if replay_changes:
        player = Challenger(policy)

        def check(move):
            d = read_json(root / move["panel"] / f"{move['match']:03}.json")
            result = replay(d, d["games"][move["seat"]], player)
            return dict(seed=d["seed"], **result)

        with ThreadPoolExecutor(3) as pool:
            report["replayed"] = list(pool.map(check, (m for m in moves if m["gain"])))
    prior = root.parent / "jepa-v115"
    if prior.exists():
        cfg, _, s = inspect_panel(prior)
        if (
            cfg["group"] != "unused"
            or cfg["seed"] != 129500000
            or cfg["rival"] != "v115.json"
        ):
            raise ValueError("unmatched compact control")
        report["vs_previous_score"] = paired(scores["matched"], s, True)
    write_games(root, results)
    with (root / "overrides.csv").open("w", newline="") as f:
        w = csv.DictWriter(
            f, fieldnames=list(moves[0]) if moves else ["panel", "match", "gain"]
        )
        w.writeheader()
        w.writerows(moves)
    (root / "verified.json").write_text(
        json.dumps(report, indent=2, allow_nan=False) + "\n"
    )
    return report


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("--replay-changes", action="store_true")
    report = audit(**vars(p.parse_args()))
    for name, r in report["panels"].items():
        print(name, r["candidate_wins"], r["rival_wins"], r["errors"], r["changes"])
    print(report["combined"], report.get("vs_previous_score"))
