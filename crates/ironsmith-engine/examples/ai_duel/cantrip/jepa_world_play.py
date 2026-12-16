"""Evaluate one-move policies against deterministic v115 reference trajectories.

A seat only reads its own current observation. Until it changes a move it
follows the reference exactly. A changed line always restarts the original
native actor and verifies its prefix. Rollouts use separate sampled nodes.
"""

import argparse
import csv
import json
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import numpy as np
from jepa_advantage import points
from jepa_features import digest
from jepa_intervene import MODE, trace
from jepa_pairwise import Paired, checked_gains
from jepa_report import interval, sign_probability
from jepa_world_arena import schedule
from jepa_worlds import Host, check_root, compare, manifest, measure, read, save

RULES = dict(max_probes=2, count=3, horizon=6, stream=2)
ARMS = ("direct", "checked")


def accept(stats):
    return (
        stats["complete"] >= 2
        and stats["net"] >= 1
        and not stats["harm"]
        and not stats["failed"]
    )


def proposals(player, rows, seat):
    last = None
    for i, row in enumerate(rows):
        if row["actor"] != seat or row["turn"] == last:
            continue
        if row.get("ask") == "ChooseTarget" and hasattr(player, "propose_target"):
            prev = rows[i - 1] if i and rows[i - 1]["actor"] == seat else None
            m = player.propose_target(row, prev)
        else:
            m = player.propose(row)
        if m is not None:
            last = row["turn"]
            yield dict(index=i, move=m)


def select(player, rows, seat, probe):
    plans = []
    for plan in proposals(player, rows, seat):
        attempts = probe(plan)
        item = dict(**plan, attempts=attempts)
        plans.append(item)
        if accept(measure(attempts)) or len(plans) == RULES["max_probes"]:
            break
    return plans


def selected(plans, arm):
    if arm not in ARMS:
        raise ValueError("unknown arm")
    for plan in plans:
        if arm == "direct" or accept(measure(plan["attempts"])):
            return plan


def evaluate(player, ref, actor):
    game = ref["game"]
    if "error" in ref["end"]:
        return []
    rows = ref["rows"]
    host = None

    def probe(plan):
        nonlocal host
        if host is None:
            host = Host(game["file"], game["pair"], "115", MODE, actor=actor)
        i = plan["index"]
        root = host.ask("seek", game["seed"], 2, i)
        check_root(rows[i], root)
        return compare(
            host,
            root,
            plan["move"]["choice"],
            count=RULES["count"],
            horizon=RULES["horizon"],
            stream=RULES["stream"],
        )

    try:
        decisions = [select(player, rows, seat, probe) for seat in (0, 1)]
    finally:
        if host:
            host.close()
    # Finish choosing for both seats before evaluating any realized alternative.
    host = None
    try:
        for plans in decisions:
            for arm in ARMS:
                plan = selected(plans, arm)
                if plan is None or "end" in plan:
                    continue
                if host is None:
                    host = Host(game["file"], game["pair"], "115", MODE)
                _, end = trace(
                    host, game["seed"], rows, plan["index"], plan["move"]["choice"]
                )
                plan["end"] = end
                if "error" in end:
                    host.close()
                    host = None
    finally:
        if host:
            host.close()
    return decisions


def run(w, refs, out, workers):
    actor = w / "actor-world"
    ck = w / "fit/paired.adv2"
    player = Paired(ck)
    cfg = json.loads((refs / "settings.json").read_text())
    games = schedule(cfg["seed"], cfg["rotation"])
    if (
        cfg["mode"] != MODE
        or cfg["games"] != games
        or any(digest(f) != v for f, v in cfg["checksums"].items())
    ):
        raise ValueError("wrong reference")
    if digest(ck) != json.loads((w / "fit/metrics.json").read_text())["sha256"]:
        raise ValueError("changed model")
    meta = dict(
        policy=digest(ck),
        actor=digest(actor),
        reference=digest(refs / "settings.json"),
        rules=RULES,
    )
    manifest(out, meta)

    def play(i):
        p = refs / f"{i:03}.json.gz"
        ref = read(p)
        if ref["game"] != games[i]:
            raise ValueError("misaligned deal")
        dest = out / p.name
        if dest.exists():
            if read(dest)["source"] != digest(p):
                raise ValueError("changed reference")
            return
        plans = evaluate(player, ref, actor)
        save(dest, dict(source=digest(p), game=ref["game"], plans=plans))
        print(
            i,
            ref["game"]["format"],
            [len(v) for v in plans],
            sum(selected(v, "checked") is not None for v in plans),
            flush=True,
        )

    with ThreadPoolExecutor(workers) as pool:
        list(pool.map(play, range(len(games))))
    report = audit(refs, out, games, player, meta)
    print(report)


def audit(refs, out, games, player, meta):
    scores = {a: [] for a in ARMS}
    log = []
    probes = Counter()
    for i, game in enumerate(games):
        path = refs / f"{i:03}.json.gz"
        ref, d = read(path), read(out / path.name)
        if d["game"] != game or digest(path) != d["source"]:
            raise ValueError("changed input")
        teacher = ref["end"]
        if "error" in teacher:
            if d["plans"]:
                raise ValueError("invalid game")
            continue
        if len(d["plans"]) != 2:
            raise ValueError("missing seat")
        for seat, plans in enumerate(d["plans"]):
            it = iter(plans)

            def confirm(plan):
                saved = next(it)
                if plan["index"] != saved["index"] or plan["move"] != saved["move"]:
                    raise ValueError("wrong choice")
                a = saved["attempts"]
                list(checked_gains(ref["rows"][plan["index"]], a))
                probes.update(measure(a))
                probes["probes"] += 1
                return a

            select(player, ref["rows"], seat, confirm)
            if next(it, None) is not None:
                raise ValueError("extra probe")
        for arm in ARMS:
            pair = []
            for seat, plans in enumerate(d["plans"]):
                plan = selected(plans, arm)
                end = teacher if plan is None else plan["end"]
                m = plan["move"] if plan else {}
                win = end.get("winner")
                gain = (
                    None
                    if "error" in end
                    else points(win, seat) - points(teacher["winner"], seat)
                )
                record = dict(
                    index=i,
                    arm=arm,
                    format=game["format"],
                    seed=game["seed"],
                    seat=seat,
                    teacher_winner=teacher["winner"],
                    winner=win,
                    error=end.get("error"),
                    gain=gain,
                    changed=int(plan is not None),
                    prompt=plan["index"] if plan else None,
                    turn=m.get("turn"),
                    teacher=m.get("original"),
                    alternative=m.get("alternative"),
                    estimate=m.get("estimate"),
                    observation=m.get("observation"),
                )
                pair.append(record)
            valid = not any(r["error"] for r in pair)
            log.extend(dict(r, included=int(valid)) for r in pair)
            if valid:
                s = sum(points(r["winner"], r["seat"]) for r in pair)
                if s != 1 + sum(r["gain"] for r in pair):
                    raise ValueError("unexplained score")
                scores[arm].append(s / 2)
    report = dict(**meta, attempts=probes, arms={})
    for arm in ARMS:
        rows = [r for r in log if r["arm"] == arm and r["included"]]
        a = np.asarray(scores[arm])
        wins = sum(r["winner"] == r["seat"] for r in rows)
        draws = sum(r["winner"] is None for r in rows)
        report["arms"][arm] = dict(
            complete=len(a),
            excluded=len(games) - len(a),
            wins=wins,
            losses=len(rows) - wins - draws,
            draws=draws,
            changed=sum(r["changed"] for r in rows),
            help=sum(r["gain"] > 0 for r in rows),
            harm=sum(r["gain"] < 0 for r in rows),
            sign_p=sign_probability(int((a > 0.5).sum()), int((a < 0.5).sum())),
            **interval(a),
        )
    with (out / "games.csv").open("w", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=list(log[0]))
        writer.writeheader()
        writer.writerows(log)
    (out / "verified.json").write_text(
        json.dumps(report, indent=2, allow_nan=False) + "\n"
    )
    return report


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for key in ("w", "refs", "out"):
        p.add_argument(key, type=Path)
    p.add_argument("--workers", type=int, default=6)
    run(**vars(p.parse_args()))
