"""Compare proposal features and rollout horizons on the same two-seat v115 deals."""

import argparse
import csv
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import torch

from jepa_adaptive import HORIZONS
from jepa_adaptive_arena import Deal, inputs
from jepa_features import digest
from jepa_intervene import MODE, trace
from jepa_pairwise import Paired
from jepa_source import ContextPlayer
from jepa_world_play import RULES, ARMS, accept, audit, select, selected
from jepa_worlds import Host, manifest, measure, save, read


def identity(p):
    m = p["move"]
    return p["index"], m["actor"], m["observation"], m["base"], m["choice"]


def choose(deal, players):
    """Decide every policy and seat before looking at the realized branches."""
    decisions = {}
    for name, player in players.items():
        for horizon, index in (("fixed", 0), ("adaptive", -1)):

            def probe(plan):
                return deal.probe(plan)[index]["attempts"]

            decisions[name + "-" + horizon] = [
                select(player, deal.ref["rows"], seat, probe) for seat in (0, 1)
            ]
    return decisions


def realize(deal, decisions):
    game = deal.game
    rows = deal.ref["rows"]
    # The archived endpoints were measured with the frozen original native actor.
    ends = {identity(p): p["end"] for plans in deal.old for p in plans if "end" in p}
    h = None
    try:
        for seats in decisions.values():
            for plans in seats:
                for arm in ARMS:
                    p = selected(plans, arm)
                    if not p or "end" in p:
                        continue
                    key = identity(p)
                    if key not in ends:
                        if h is None:
                            h = Host(game["file"], game["pair"], "115", MODE)
                        _, end = trace(
                            h, game["seed"], rows, p["index"], p["move"]["choice"]
                        )
                        if "error" in end:
                            h.close()
                            h = None
                        ends[key] = end
                    p["end"] = ends[key]
    finally:
        if h:
            h.close()


def coverage(w, out, games):
    # Fix the proposal population here, including second probes skipped after
    # a successful first probe in actual adaptive play.
    log = []
    for i, game in enumerate(games):
        deal = Deal(w, out, i, game)
        try:
            for seat, plans in enumerate(deal.old):
                for rank, p in enumerate(plans):
                    stages = deal.probe(p)
                    if stages[0]["attempts"] != p["attempts"]:
                        raise ValueError("baseline mismatch")
                    stats = [measure(s["attempts"]) for s in stages]
                    first, last = stats[0], stats[-1]
                    m = p["move"]
                    end = p.get("end", {})
                    changed = (
                        rank == 0
                        and "winner" in end
                        and end["winner"] != deal.ref["end"]["winner"]
                    )
                    log.append(
                        dict(
                            seed=game["seed"],
                            seat=seat,
                            index=p["index"],
                            ask=m["ask"],
                            teacher=m["original"],
                            choice=m["alternative"],
                            horizon=stages[-1]["horizon"],
                            initial=first["complete"],
                            extended=last["complete"],
                            rejected=last["rejected"],
                            failed=last["failed"],
                            unfinished=last["censored"],
                            help=last["help"],
                            harm=last["harm"],
                            approved=accept(last),
                            decisive=changed,
                            actual_help=changed and seat == end["winner"],
                        )
                    )
        finally:
            deal.close()
    with (out / "coverage.csv").open("w", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=list(log[0]))
        writer.writeheader()
        writer.writerows(log)
    decisive = [r for r in log if r["decisive"]]

    def count(rows):
        return dict(
            probes=len(rows),
            before=sum(r["initial"] for r in rows),
            after=sum(r["extended"] for r in rows),
            before_any=sum(r["initial"] > 0 for r in rows),
            after_any=sum(r["extended"] > 0 for r in rows),
            approved=sum(r["approved"] for r in rows),
            censored=sum(r["unfinished"] for r in rows),
            errors=sum(r["failed"] for r in rows),
            rejected=sum(r["rejected"] for r in rows),
            horizons=Counter(r["horizon"] for r in rows),
        )

    return dict(all=count(log), decisive=count(decisive))


def run(w, out, workers):
    torch.set_num_threads(1)
    games = inputs(w, out)
    paired = w / "fit/paired.adv2"
    context = out / "target.adv3"
    if digest(context) != json.loads((out / "fit.json").read_text())["sha256"]:
        raise ValueError("wrong target model")
    players = {"paired": Paired(paired), "source": ContextPlayer(paired, context)}
    settings = {}
    for name in players:
        for horizon in ("fixed", "adaptive"):
            arm = name + "-" + horizon
            cfg = dict(
                policy=digest(paired),
                source=digest(context) if name == "source" else None,
                rules=RULES,
                horizons=list(HORIZONS if horizon == "adaptive" else HORIZONS[:1]),
                cache=digest(out / "cache/settings.json"),
            )
            manifest(out / arm, cfg)
            settings[arm] = cfg

    def play(i):
        game = games[i]
        d = Deal(w, out, i, game)
        try:
            if "winner" not in d.ref["end"]:
                raise ValueError("incomplete reference")
            decisions = choose(d, players)
        finally:
            d.close()
        realize(d, decisions)
        if decisions["paired-fixed"] != d.old:
            raise ValueError(("changed paired policy", i))
        for name, plans in decisions.items():
            dest = out / name / f"{i:03}.json.gz"
            data = dict(game=game, source=d.sha, plans=plans)
            if dest.exists():
                if read(dest) != data:
                    raise ValueError("replay mismatch")
            else:
                save(dest, data)
        print("verified", i, flush=True)

    with ThreadPoolExecutor(workers) as pool:
        list(pool.map(play, range(len(games))))
    result = {"coverage": coverage(w, out, games)}
    for name, cfg in settings.items():
        player = players[name.split("-")[0]]
        report = audit(w / "reference", out / name, games, player, cfg)
        result[name] = report["arms"]
    (out / "arena.json").write_text(
        json.dumps(result, indent=2, allow_nan=False) + "\n"
    )
    print(result)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("w", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--workers", type=int, default=4)
    run(**vars(p.parse_args()))
