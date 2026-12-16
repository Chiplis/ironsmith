"""Check a specific response on new shuffles of its original Legacy matchup."""

import argparse
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
from collections import Counter

from evaluate import decks
from jepa_features import PASS, STACK, unpack, digest
from jepa_intervene import MODE, alternatives, trace
from jepa_advantage import points
from search import Host


def single_spell(d):
    # A history event can carry the stack zone, even after a spell resolves.
    stack = [
        i
        for i, c in enumerate(d["cats"][0])
        if c[0] == STACK and d["kind"][0, i] in (3, 4, 8)
    ]
    if len(stack) == 1:
        i = stack[0]
        if d["kind"][0, i] == 3 and not d["nums"][0, i, 85]:
            return i


def response(row, names, daze=False):
    if row["ask"] != "Priority":
        return
    moves = alternatives(row)
    if not moves:
        return
    x = bytes.fromhex(row["x"])
    d = unpack([x])
    if d["cats"][0, x[3] + row["base"], 7] != PASS:
        return
    t = single_spell(d)
    if t is None or d["cats"][0, t, 2] != (1 if daze else 2):
        return
    if daze and names[d["card"][0, t]] != "Brainstorm":
        return
    spell = "Daze" if daze else "Force of Will"
    for move in moves:
        ref = d["ptrs"][0, x[3] + move, 0]
        if ref != 255 and names[d["card"][0, ref]] == spell:
            return move, names[d["card"][0, t]], round(float(d["nums"][0, t, 3]) * 8)


def run(out, count, workers, daze=False):
    pair = [8, 4] if daze else [36, 39]
    file, split = ("fresh.json", "test") if daze else ("train.json", "train")
    if any(
        decks(file)[i]["format"] != "legacy" or decks(file)[i]["split"] != split
        for i in pair
    ):
        raise ValueError("wrong Legacy pair")
    names = ["unknown"] + json.loads(Path("names.json").read_text())
    out.mkdir(exist_ok=True, parents=True)
    config = dict(
        schema=2,
        spell="Daze" if daze else "Force of Will",
        pair=pair,
        seed=131700000 if daze else 131600000,
        count=count,
        checksums={f: digest(f) for f in (file, "actor", "names.json", "v115.json")},
    )
    manifest = out / "settings.json"
    if manifest.exists() and json.loads(manifest.read_text()) != config:
        raise ValueError("changed run")
    manifest.write_text(json.dumps(config, indent=2))

    def play(i):
        path = out / f"{i:03}.json"
        seed = config["seed"] + 101 * i
        if path.exists():
            d = json.loads(path.read_text())
            if d["seed"] != seed:
                raise ValueError("wrong deal")
            return d
        h = Host(file, pair, "115", MODE)
        d = dict(seed=seed, interventions=[])
        try:
            rows, d["teacher"] = trace(h, seed)
            if "winner" in d["teacher"]:
                seen = set()
                for j, row in enumerate(rows):
                    choice = response(row, names, daze)
                    if choice is None:
                        continue
                    move, name, cost = choice
                    category = "expensive" if cost >= 3 else "cheap"
                    seat = row["actor"]
                    if (seat, category) in seen:
                        continue
                    seen.add((seat, category))
                    _, end = trace(h, seed, rows, j, move)
                    event = dict(
                        category=category,
                        spell=name,
                        turn=row["turn"],
                        seat=seat,
                        index=j,
                        base=row["base"],
                        move=move,
                        end=end,
                    )
                    d["interventions"].append(event)
                    if "winner" in end:
                        event["gain"] = points(end["winner"], seat) - points(
                            d["teacher"]["winner"], seat
                        )
                    elif end.get("error") == "prompt cap":
                        break
        finally:
            h.close()
        temp = path.with_suffix(".tmp")
        temp.write_text(json.dumps(d))
        temp.replace(path)
        print(i, len(d["interventions"]), flush=True)
        return d

    with ThreadPoolExecutor(workers) as pool:
        games = list(pool.map(play, range(count)))
    summary = dict(games=len(games), failed=sum("error" in g["teacher"] for g in games))
    for category in ("Brainstorm",) if daze else ("cheap", "expensive", "Sneak Attack"):
        outcomes = Counter()
        for g in games:
            for r in g["interventions"]:
                if category in (r["category"], r["spell"]):
                    v = r.get("gain")
                    outcomes[
                        (
                            "error"
                            if v is None
                            else "help" if v > 0 else "harm" if v < 0 else "same"
                        )
                    ] += 1
        summary[category] = outcomes
    (out / "summary.json").write_text(json.dumps(summary, indent=2))
    print(summary)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("out", type=Path)
    p.add_argument("--count", type=int, default=48)
    p.add_argument("--workers", type=int, default=2)
    p.add_argument(
        "--daze",
        action="store_true",
        help="test Daze on own Brainstorm in the benchmark matchup",
    )
    run(**vars(p.parse_args()))
