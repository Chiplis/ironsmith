"""Join frozen training opening offers with completed teacher outcomes only."""

from collections import defaultdict
from itertools import combinations
from pathlib import Path
import json
import numpy as np
from jepa_frontier import load, check
from jepa_features import digest
from jepa_boundaries import check as check_teacher
from jepa_sevens import LIMIT, validate, requests
from jepa_london import ARMS, Opening


def labels(a):
    """Seat-zero outright result. Exclude incomplete games and draws from paired ranking."""
    archive = load(a / "boundaries/settings.json")
    bulk = load(a / "bulk-data-1/settings.json")
    subset = requests(archive["jobs"], bulk["plan"])
    data = {}
    inputs = {}
    for j in list(range(LIMIT)) + list(range(396, 396 + LIMIT)):
        job = archive["jobs"][j]
        p = a / f"boundaries/{j:04}.json.gz"
        inputs[str(p.relative_to(a))] = digest(p)
        for g, seed in zip(load(p), job["seeds"], strict=True):
            check_teacher(g, job, seed)
            winner = g["end"].get("winner")
            data[seed] = None if winner not in (0, 1) else 1 - winner
    sig = digest(a / "bulk-data-1/settings.json")
    for j in range(LIMIT // 8):
        p = a / f"bulk-data-1/{j:03}.npz"
        inputs[str(p.relative_to(a))] = digest(p)
        with np.load(p, allow_pickle=False) as pack:
            meta = json.loads(str(pack["meta"]))
            e = pack["examples"]
            check(
                meta["hashes"] == [sig, str(j)]
                and meta["counts"]["games"] == 32
                and np.array_equal(e["action"], e["base"])
                and np.array_equal(e["teacher"], e["winner"]),
                "unexpected bulk data",
            )
            missing = 0
            expected = set()
            for job in bulk["plan"][j * 8 : j * 8 + 8]:
                for seed in job["seeds"]:
                    expected.add(seed)
                    rows = e[e["deal"] == seed]
                    if not len(rows):
                        data[seed] = None
                        missing += 1
                        continue
                    y = np.where(rows["seat"] == 0, rows["winner"], 1 - rows["winner"])
                    check(
                        (rows["fold"] == job["fold"]).all()
                        and (y == y[0]).all()
                        and y[0] in (0.0, 1.0, 0.5),
                        "inconsistent bulk result",
                    )
                    data[seed] = int(y[0]) if y[0] != 0.5 else None
            check(
                missing == meta["counts"].get("errors", 0)
                and set(e["deal"]) <= expected,
                "missing teacher deal",
            )
    check(
        set(data) == {s for j in subset for s in j["seeds"]}
        and len(data) == LIMIT * 12,
        "incomplete schedule",
    )
    return data, inputs


def pairwise(groups, fold):
    """Several different shuffles of the same ordered decks, right after the mulligan."""
    rows = []
    for (group, left, right), listings in sorted(groups.items()):
        check(len(listings) <= 6 and left != right, "unexpected repeats")
        for a, b in combinations(listings, 2):
            if a["winner"] == b["winner"]:
                continue
            check(
                a["seed"] != b["seed"] and a["fold"] == b["fold"] == fold[group],
                "misaligned pair",
            )
            rows.append(
                dict(
                    group=group,
                    fold=fold[group],
                    left=left,
                    right=right,
                    seeds=[a["seed"], b["seed"]],
                    y=a["winner"] - b["winner"],
                    **{
                        k: (a["x"][0][k] - a["x"][1][k]) - (b["x"][0][k] - b["x"][1][k])
                        for k in ARMS
                    },
                )
            )
    check(bool(rows), "no opposite outcomes")
    return {k: np.asarray([r[k] for r in rows]) for k in rows[0]}


def assemble(a, y, train):
    src = a / "sevens"
    plan = load(src / "settings.json")
    ref = load(src / "result.json")
    check(
        ref["plan"] == digest(src / "settings.json")
        and len(ref["files"]) == 2 * LIMIT
        and ref["games"] == 3648
        and plan["boundary"] == digest(a / "boundaries/settings.json")
        and plan["bulk"] == digest(a / "bulk-data-1/settings.json")
        and plan["jobs"]
        == requests(
            load(a / "boundaries/settings.json")["jobs"],
            load(a / "bulk-data-1/settings.json")["plan"],
        ),
        "invalid sevens",
    )
    for k, h in plan["files"].items():
        check(digest(k) == h, "changed deck file")
    corpus = load(Path("train.json"))
    decks = corpus["decks"]
    encoder = Opening(corpus["cards"])
    groups = defaultdict(list)
    fold = {}
    records = []
    seen = set()
    for j, job in enumerate(plan["jobs"]):
        if (job["fold"] == 0) != train:
            continue
        p = src / f"{j:03}.json.gz"
        check(ref["files"][p.name] == digest(p), "changed hands")
        archive = load(p)
        check(archive["plan"] == ref["plan"], "stale opening")
        data = archive["record"]
        validate(data, job, decks)
        group = j // 2
        check(fold.setdefault(group, job["fold"]) == job["fold"], "split error")
        for row in data["games"]:
            seed = row["seed"]
            check(seed not in seen, "duplicate game")
            seen.add(seed)
            if y[seed] is None:
                continue
            order = job["pair"][::-1] if seed & 1 else job["pair"]
            mains = [decks[k]["main"] for k in order]
            x = [
                encoder.encode(seat["initial"], mains[i], mains[1 - i])
                for i, seat in enumerate(row["seats"])
            ]
            groups[group, *order].append(
                dict(seed=seed, winner=y[seed], fold=job["fold"], x=x)
            )
            records.append(
                dict(
                    seed=seed,
                    group=group,
                    fold=job["fold"],
                    winner=y[seed],
                    order=order,
                    **{k: np.stack([s[k] for s in x]) for k in ARMS},
                )
            )
    check(
        len(seen) == len(fold) * 12 and len(fold) == (124 if train else 180),
        "incomplete split",
    )
    decisions = {k: np.stack([r[k] for r in records]) for k in records[0]}
    return pairwise(groups, fold), decisions, fold
