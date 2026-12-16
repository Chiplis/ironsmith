"""Fresh v115 games on the previously identified targeting matchups."""

import argparse
import csv
import json
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import torch
from jepa_advantage import points
from jepa_boomerang import MATCHES, FURY
from jepa_features import digest
from jepa_intervene import MODE, trace
from jepa_pairwise import Paired
from jepa_source import ContextPlayer, context
from jepa_source_history import adjacent
from jepa_worlds import Host, manifest, save, read

# One high-confidence target intervention per game. No card-name filters.
MARGIN = 0.10
PAIRS = MATCHES + FURY


def decide(players, rows, seat, prompt=None):
    picks = {}
    for i, r in enumerate(rows):
        if (
            (prompt is not None and i != prompt)
            or r["actor"] != seat
            or r["ask"] != "ChooseTarget"
        ):
            continue
        prev = adjacent(r, rows[i - 1]) if i else None
        for label, player in players.items():
            if label in picks:
                continue
            move = player.propose(r, prev)
            if move is None or move["estimate"] < MARGIN:
                continue
            k, _ = context(r, prev, [move["choice"]])
            picks[label] = dict(index=i, move=move, source=player.names[int(k[0, 0])])
        if len(picks) == len(players):
            break
    return picks


def replay_swings(d):
    """Restart the original executable and verify both lines of each changed result."""
    meta = d["meta"]
    game = meta["seed"]
    teacher = d["teacher"]
    changes = {
        (p["index"], p["move"]["choice"])
        for p in d["picks"].values()
        if "winner" in p["end"] and p["end"]["winner"] != teacher["winner"]
    }
    if not changes:
        return
    h = Host(meta["file"], meta["pair"], "115", MODE)
    try:
        rows, end = trace(h, game)
        if end != teacher or rows != d["rows"]:
            raise ValueError("v115 replay mismatch")
        for index, choice in sorted(changes):
            _, end = trace(h, game, rows, index, choice)
            if any(
                end != p["end"]
                for p in d["picks"].values()
                if (p["index"], p["move"]["choice"]) == (index, choice)
            ):
                raise ValueError("changed result failed replay")
    finally:
        h.close()


def run(w, out, workers, count, seed, prior_prompts, verify_swings):
    torch.set_num_threads(1)
    paired = w / "fit/paired.adv2"
    ck = out / "target.adv3"
    players = {
        "paired": Paired(paired),
        "masked": ContextPlayer(paired, ck, use_source=False),
        "source": ContextPlayer(paired, ck),
    }
    # Prior matches were selected by two manual rules. They are a diagnostic,
    # separate from the prospective, unfiltered target panel.
    cases = []
    if prior_prompts:
        for sub in ("transfer", "transfer2", "fury"):
            for path in sorted((w / sub).glob("*.json.gz")):
                prior = read(path)
                if "row" in prior:
                    cases.append(prior)
        if not cases or len({x["seed"] for x in cases}) != len(cases):
            raise ValueError("invalid prior examples")
    name = "prior" if prior_prompts else "panel"
    folder = out / name
    manifest(
        folder,
        dict(
            mode=MODE,
            count=len(cases) if prior_prompts else count,
            seed=[r["seed"] for r in cases] if prior_prompts else seed,
            margin=MARGIN,
            pairs=list(map(list, PAIRS)),
            checksums={
                str(f): digest(f)
                for f in (
                    "train.json",
                    "fresh.json",
                    "shifted.json",
                    "actor",
                    "names.json",
                    "v115.json",
                    paired,
                    ck,
                )
            },
        ),
    )

    def game(i):
        path = folder / f"{i:04}.json.gz"
        prompt = None
        if prior_prompts:
            case = cases[i]
            s, file, (a, b), prompt = (
                case["seed"],
                case["file"],
                case["pair"],
                case["index"],
            )
        else:
            file, a, b = PAIRS[i % len(PAIRS)]
            # Alternate starting seats within each repeated matchup.
            s = seed + 101 * i + (i // len(PAIRS)) % 2
        seat = 1 - (s & 1)
        meta = dict(file=file, pair=[a, b], seat=seat, seed=s)
        if not path.exists():
            h = Host(file, [a, b], "115", MODE)
            try:
                rows, teacher = trace(h, s)
                picks = (
                    decide(players, rows, seat, prompt) if "winner" in teacher else {}
                )
                results = {}
                for p in picks.values():
                    idx, opt = p["index"], p["move"]["choice"]
                    if (idx, opt) not in results:
                        _, results[idx, opt] = trace(h, s, rows, idx, opt)
                        if "error" in results[idx, opt]:
                            h.close()
                            h = Host(file, [a, b], "115", MODE)
                    p["end"] = results[idx, opt]
                save(path, dict(meta=meta, teacher=teacher, rows=rows, picks=picks))
            finally:
                h.close()
        d = read(path)
        if d["meta"] != meta:
            raise ValueError("wrong game")
        if prior_prompts and (
            d["rows"][prompt] != case["row"]
            or d["teacher"] != case["teacher"]
            or seat != case["actor"]
        ):
            raise ValueError("different historical prompt")
        expected = (
            decide(players, d["rows"], seat, prompt) if "winner" in d["teacher"] else {}
        )
        if expected != {
            label: {k: v for k, v in p.items() if k != "end"}
            for label, p in d["picks"].items()
        }:
            raise ValueError("unreproducible choice")
        if verify_swings:
            replay_swings(d)
        return d

    stats = {k: Counter() for k in players}
    log = []
    with ThreadPoolExecutor(workers) as pool:
        for d in pool.map(
            game, range(len(cases) if prior_prompts else len(PAIRS) * count)
        ):
            t = d["teacher"]
            for label, c in stats.items():
                p = d["picks"].get(label, {})
                end = p.get("end", t)
                seat = d["meta"]["seat"]
                m = p.get("move", {})
                if "error" in end:
                    c["failed"] += 1
                    gain = None
                else:
                    gain = points(end["winner"], seat) - points(t["winner"], seat)
                    c["scored"] += 1
                    c["points"] += points(end["winner"], seat)
                    c["v115"] += points(t["winner"], seat)
                    c["changed"] += int(bool(p))
                    c["help" if gain > 0 else "harm" if gain < 0 else "same"] += 1
                log.append(
                    dict(
                        **d["meta"],
                        player=label,
                        source=p.get("source"),
                        index=p.get("index"),
                        original=m.get("original"),
                        choice=m.get("alternative"),
                        estimate=m.get("estimate"),
                        winner=end.get("winner"),
                        baseline=t.get("winner"),
                        error=end.get("error"),
                        gain=gain,
                    )
                )
    with (out / f"{name}.csv").open("w", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=list(log[0]))
        writer.writeheader()
        writer.writerows(log)
    (out / f"{name}.json").write_text(json.dumps(stats, indent=2) + "\n")
    print(stats)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("w", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--workers", type=int, default=3)
    p.add_argument("--count", type=int, default=16)
    p.add_argument("--seed", type=int, default=135000000)
    p.add_argument("--prior-prompts", action="store_true")
    p.add_argument("--verify-swings", action="store_true")
    run(**vars(p.parse_args()))
