"""On development deals only, measure whether one missed move changes the winner."""

import argparse
import csv
from collections import defaultdict
from concurrent.futures import ThreadPoolExecutor, as_completed
import json
from pathlib import Path
import random

from jepa_advantage import describe
from jepa_campaign import settings
from jepa_features import digest, unpack
from jepa_intervene import MODE
from jepa_turn import tempo_options
from jepa_worlds import Host, read, save, manifest, fingerprint


def candidates(ref, names, limit=32):
    seat = 1 - ref["end"]["winner"]
    groups = defaultdict(list)
    seen = set()
    for i, r in enumerate(ref["rows"]):
        if r["actor"] != seat or r["turn"] > 14:
            continue
        raw = bytes.fromhex(r["x"])
        options = set(tempo_options(r, True))
        base = describe(r, r["base"], names)
        phase = int(unpack([raw])["cats"][0, 0, 3])
        for move in range(raw[4]):
            if move == r["base"]:
                continue
            alt = describe(r, move, names)
            label = (r["turn"], r["ask"], base, alt)
            if label in seen or base == alt:
                continue
            seen.add(label)
            family = base.split()[0] + "-" + alt.split()[0]
            groups[family].append(
                dict(
                    index=i,
                    seat=seat,
                    turn=r["turn"],
                    ask=r["ask"],
                    phase=phase,
                    base=r["base"],
                    move=move,
                    teacher=base,
                    alternative=alt,
                    observation=fingerprint(r),
                    searched=move in options,
                )
            )
    rng = random.Random(619)
    for g in groups.values():
        rng.shuffle(g)
    result = []
    while len(result) < limit:
        pending = [k for k, v in groups.items() if v]
        if not pending:
            break
        rng.shuffle(pending)
        for k in pending[: limit - len(result)]:
            result.append(groups[k].pop())
    return result


def replay(game, c):
    h = Host(game["file"], game["pair"], "115", MODE)
    try:
        row = h.ask("start", game["seed"], 2)
        index = 0
        while "x" in row:
            if index >= 1800:
                return dict(error="prompt cap")
            move = row["base"]
            if index == c["index"]:
                if (
                    row["actor"] != c["seat"]
                    or c["base"] != move
                    or c["observation"] != fingerprint(row)
                ):
                    raise ValueError("unexpected development prompt")
                move = c["move"]
            row = h.ask("play" if index else "finish", move)
            index += 1
        if index <= c["index"]:
            raise ValueError("missed intervention")
        return row
    finally:
        h.close()


def run(root, workers):
    refs = root / "dev"
    baseline = root / "resources-segments"
    cfg = settings("development")
    if json.loads((refs / "settings.json").read_text()) != cfg or json.loads(
        (baseline / "settings.json").read_text()
    )["schedule"] != digest(refs / "settings.json"):
        raise ValueError("requires development-only inputs")
    out = root / "reach"
    manifest(
        out,
        dict(
            deals=digest(refs / "settings.json"),
            model=digest(baseline / "settings.json"),
            program=digest(__file__),
            actor=digest("actor"),
        ),
    )
    names = ["unknown"] + json.loads(Path("names.json").read_text())
    todo = []
    for i, g in enumerate(cfg["games"]):
        ref = read(refs / f"{i:03}.json.gz")
        if ref["game"] != g:
            raise ValueError("wrong reference")
        if ref["end"].get("winner") not in (0, 1):
            continue
        seat = 1 - ref["end"]["winner"]
        if read(baseline / f"{i:03}-{seat}.json.gz")["end"].get("winner") == seat:
            continue
        todo.extend((i, j, g, c) for j, c in enumerate(candidates(ref, names)))
    # Alternate deals between successive trials.
    todo.sort(key=lambda t: (t[1], t[0]))
    print("planned", len(todo), len({i for i, _, _, _ in todo}), flush=True)

    def evaluate(item):
        i, j, g, c = item
        path = out / f"{i:03}-{j:02}.json.gz"
        if not path.exists():
            save(path, dict(game=g, action=c, end=replay(g, c)))
        record = read(path)
        if record["game"] != g or record["action"] != c:
            raise ValueError("stale replay")
        end = record["end"]
        return dict(
            game=i,
            trial=j,
            **c,
            won=int(end.get("winner") == c["seat"]),
            error=end.get("error"),
        )

    records = []
    with ThreadPoolExecutor(workers) as pool:
        for job in as_completed([pool.submit(evaluate, t) for t in todo]):
            records.append(job.result())
            if len(records) % 40 == 0:
                print(
                    len(records),
                    sum(x["won"] for x in records),
                    len({x["game"] for x in records if x["won"]}),
                    flush=True,
                )
    with (out / "effects.csv").open("w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=list(records[0]))
        w.writeheader()
        w.writerows(sorted(records, key=lambda r: (r["game"], r["trial"])))
    report = dict(
        changes=len(records),
        errors=sum(bool(x["error"]) for x in records),
        wins=sum(x["won"] for x in records),
        deals=len({x["game"] for x in records}),
        rescued=len({x["game"] for x in records if x["won"]}),
        outside_menu=sum(x["won"] for x in records if not x["searched"]),
    )
    (out / "result.json").write_text(json.dumps(report, indent=2) + "\n")
    print(report)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("--workers", type=int, default=4)
    run(**vars(p.parse_args()))
