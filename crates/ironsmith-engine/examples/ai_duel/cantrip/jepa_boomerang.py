"""Transfer tests of two targeting decisions found by paired simulations."""

import argparse
from concurrent.futures import ThreadPoolExecutor
from collections import Counter
import json
from pathlib import Path
from evaluate import decks
from jepa_features import unpack, digest, BATTLE
from jepa_advantage import describe, points
from jepa_intervene import trace, MODE
from jepa_worlds import Host, manifest, fingerprint, save, read

MATCHES = [
    ("train.json", 16, 64),
    ("fresh.json", 55, 53),
    ("fresh.json", 55, 54),
    ("shifted.json", 66, 62),
    ("shifted.json", 67, 63),
    ("shifted.json", 66, 64),
]
FURY = [
    ("fresh.json", opp, deck)
    for deck, opponents in [(2, (0, 7, 9)), (68, (67, 69, 76))]
    for opp in opponents
]


def fury_target(prev, row, names):
    """At Fury's first target prompt, use its four damage if v115 declines."""
    if "truth" in row:
        raise ValueError("hidden labels")
    if row["ask"] != "ChooseTarget" or describe(row, row["base"], names) != "Done":
        return
    raw = bytes.fromhex(row["x"])
    d = unpack([raw])
    source = d["ptrs"][0, 0, 3]
    if (
        source == 255
        or d["nums"][0, 0, 6] != 0
        or names[d["card"][0, source]] != "Fury"
        or d["cats"][0, source, 2] != 1
    ):
        return
    choices = []
    for i in range(raw[4]):
        j = d["ptrs"][0, raw[3] + i, 0]
        if (
            j == 255
            or d["kind"][0, j] != 3
            or d["cats"][0, j, 0] != BATTLE
            or d["cats"][0, j, 2] != 2
        ):
            continue
        obj = d["nums"][0, j]
        remaining = float(obj[1] - obj[69]) * 8
        if obj[5] and 0 < remaining <= 4:
            choices.append((float(obj[0]), remaining, -i))
    if choices:
        return -max(choices)[-1]


def target(prev, row, names):
    if "truth" in row or "truth" in prev:
        raise ValueError("hidden labels")
    if (
        row["ask"] != "ChooseTarget"
        or prev["ask"] != "Priority"
        or prev["actor"] != row["actor"]
        or prev["turn"] != row["turn"]
        or describe(prev, prev["base"], names) != "CastSpell Boomerang Basics"
    ):
        return
    raw = bytes.fromhex(row["x"])
    data = unpack([raw])

    def card(i):
        ptr = data["ptrs"][0, raw[3] + i, 0]
        if ptr == 255 or data["kind"][0, ptr] != 3 or data["cats"][0, ptr, 0] != BATTLE:
            return None
        return names[data["card"][0, ptr]], int(data["cats"][0, ptr, 2])

    if card(row["base"]) != ("Tablet of Discovery", 2):
        return
    return next(
        (i for i in reversed(range(raw[4])) if card(i) == ("Stormchaser's Talent", 1)),
        None,
    )


def trial(h, seed, names, choose=target):
    rows, teacher = trace(h, seed)
    d = dict(seed=seed, teacher=teacher)
    if "winner" not in teacher:
        return d
    for i in range(1, len(rows)):
        r = rows[i]
        alt = choose(rows[i - 1], r, names)
        if alt is None:
            continue
        _, end = trace(h, seed, rows, i, alt)
        d.update(
            index=i,
            actor=r["actor"],
            turn=r["turn"],
            base=r["base"],
            choice=alt,
            prior=rows[i - 1],
            row=r,
            observation=fingerprint(r),
            end=end,
        )
        if "winner" in end:
            d["gain"] = points(end["winner"], r["actor"]) - points(
                teacher["winner"], r["actor"]
            )
        break
    return d


def run(out, count, workers, seed=133500000, fury=False):
    matches = FURY if fury else MATCHES
    choose = fury_target if fury else target
    names = ["unknown"] + json.loads(Path("names.json").read_text())
    cfg = dict(
        seed=seed,
        mode=MODE,
        count=count,
        pairs=[list(m) for m in matches],
        checksums={
            f: digest(f)
            for f in (
                "train.json",
                "fresh.json",
                "shifted.json",
                "actor",
                "v115.json",
                "names.json",
            )
        },
    )
    manifest(out, cfg)

    def play(j):
        file, a, b = matches[j]
        fmt = decks(file)[b]["format"]
        if fury and "Fury" not in decks(file)[b]["main"]:
            raise ValueError("missing Fury")
        if any(
            decks(file)[i]["split"] != ("train" if file == "train.json" else "test")
            or decks(file)[i]["format"] != (fmt if fury else "pioneer")
            for i in (a, b)
        ):
            raise ValueError("wrong pair")
        # deal_format swaps the deck order on odd seeds.
        pair = [a, b]
        h = None
        try:
            for i in range(count):
                path = out / f"{j}-{i:03}.json.gz"
                seed = cfg["seed"] + 101 * (count * j + i)
                if path.exists():
                    d = read(path)
                    if d["seed"] != seed or d["pair"] != pair or d["file"] != file:
                        raise ValueError("mismatch")
                    continue
                if h is None:
                    h = Host(file, pair, "115", MODE)
                d = trial(h, seed, names, choose)
                # A capped stream is still awaiting a play command. A new deal
                # must start in a fresh actor, or the first command is lost.
                if "error" in d["teacher"] or "error" in d.get("end", {}):
                    h.close()
                    h = None
                if "actor" in d and d["actor"] != 1 - (seed & 1):
                    raise ValueError("unexpected actor")
                save(path, dict(file=file, pair=pair, **d))
                print(j, i, d.get("gain", "-"), flush=True)
        finally:
            if h is not None:
                h.close()

    with ThreadPoolExecutor(workers) as pool:
        list(pool.map(play, range(len(matches))))
    stats = {}
    for j in range(len(matches)):
        c = Counter()
        for i in range(count):
            d = read(out / f"{j}-{i:03}.json.gz")
            if "gain" in d:
                if choose(d["prior"], d["row"], names) != d["choice"]:
                    raise ValueError("unreproducible")
                c[{0: "same", 1: "help", -1: "harm"}[d["gain"]]] += 1
            elif "error" in d["teacher"] or "end" in d:
                c["failed"] += 1
            else:
                c["no_match"] += 1
        stats[j] = c
    (out / "summary.json").write_text(json.dumps(stats, indent=2))
    print(stats)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("out", type=Path)
    p.add_argument("--count", type=int, default=24)
    p.add_argument("--seed", type=int, default=133500000)
    p.add_argument("--fury", action="store_true")
    p.add_argument("--workers", type=int, default=4)
    run(**vars(p.parse_args()))
