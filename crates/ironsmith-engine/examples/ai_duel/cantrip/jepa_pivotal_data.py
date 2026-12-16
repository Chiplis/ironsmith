"""Separate the matched continuation training data from unseen reverse fixtures."""

import json
from pathlib import Path
import time
import numpy as np
from jepa_bulk import settings as bulk_plan
from jepa_features import digest
from jepa_deltas import jobs, source
from jepa_race import assets
from jepa_scale import RUNS
from jepa_worlds import manifest
from jepa_card_data import EXAMPLE
from network import PIN

HERE = Path(__file__).resolve().parent
SEED = 62813
BATCH = 128
ARMS = ("jepa", "control")
CODE = (
    "jepa_pivotal.py",
    "jepa_pivotal_data.py",
    "jepa_pivotal_train.py",
    "jepa_pivotal_check.py",
    "test_jepa_pivotal.py",
    "jepa_scale.py",
    "jepa_bulk.py",
    "jepa_transformer.py",
    "jepa_card_train.py",
    "jepa_card_data.py",
    "jepa_deltas.py",
    "jepa_boundaries.py",
    "jepa_features.py",
    "jepa_race.py",
    "jepa_worlds.py",
    "network.py",
)


def check(test, reason):
    if not test:
        raise ValueError(reason)


def read(path):
    return json.loads(path.read_text())


def windows():
    # Each 8-matchup group has 32 scheduled teacher deals. The last
    # 13 previously unused teacher-only groups from the first ordering
    # are distributed across the new training windows.
    return [
        [[0, i], [1, i]] + ([[1, 25 + (i - 50) // 3]] if (i - 50) % 3 == 0 else [])
        for i in range(50, 87)
    ]


def schedule(plan, bulk):
    check(len(plan) == len(bulk) == 792, "unexpected job count")
    train = plan[:304] + bulk[:200]
    for window in windows():
        for b, i in window:
            train.extend((plan, bulk)[b][8 * i : 8 * i + 8])
    held = plan[88 * 8 : 99 * 8]
    old = plan[38 * 8 : 49 * 8]

    def pairs(group):
        return {tuple(sorted(j["pair"])) for j in group}

    def ids(group):
        return [s for g in group for s in g["seeds"]]

    # Some of the training-only tests reuse unordered matchups from the
    # previous prediction comparison. No test matchup is used for fitting.
    check(
        len(train) == 1200
        and len(pairs(train)) == 304
        and len(held) == len(pairs(held)) == 88
        and len(old) == 88,
        "wrong matchup count",
    )
    check(pairs(train).isdisjoint(pairs(held + old)), "one direction used in fitting")
    check(
        len(set(ids(train + held + old))) == len(ids(train + held + old)) == 5504,
        "overlapping seed",
    )
    check(len({g["format"] for g in held}) == 6, "wrong formats")
    return dict(
        train_deals=len(ids(train)),
        training_matchups=len(pairs(train)),
        test=held,
        previously_checked_matchups=len(pairs(old) & pairs(held)),
        train_ids=sorted(ids(train)),
    )


def register(a):
    out = a / "pivotal"
    first = a / "scale-38x25"
    plan = read(first / "settings.json")
    frozen = read(first / "result.json")
    check(
        digest(first / "settings.json") == frozen["schedule"] and plan["names"] == RUNS,
        "warm start changed",
    )
    paths = [
        "card-games-0/settings.json",
        "card-data-0/settings.json",
        "bulk-data-1/settings.json",
        "scale-38x25/settings.json",
        "scale-38x25/result.json",
    ]
    check(
        read(a / paths[0]) == source(a, 0)
        and read(a / paths[1])
        == dict(source=digest(a / paths[0]), packer=digest(HERE / "jepa_card_data.py")),
        "counterfactual source",
    )
    check(read(a / paths[2]) == bulk_plan(a, 1), "teacher source")
    condition = plan["models"]["jepa"]
    check(
        condition == dict(plan["models"]["control"], weight=1.0)
        and plan["models"]["control"]["weight"] == 0
        and condition["seed"] == 2704
        and condition["pin"] == PIN
        and condition["size"] == "medium"
        and condition["assets"] == assets()
        and condition["full"]
        and condition["epochs"] == 1
        and len(condition["shards"]) == 63
        and (condition["limit"], condition["bulk_limit"]) == (38, 25),
        "warm start mismatch",
    )
    check(
        all(digest(HERE / f) == h for f, h in condition["sources"].items()),
        "architecture drift",
    )
    for arm in ARMS:
        folder = a / RUNS[arm]
        check(
            read(folder / "settings.json") == plan["models"][arm]
            and digest(folder / "model.pt") == frozen["models"][arm],
            "wrong warm checkpoint",
        )
    cfg = dict(
        schema=1,
        seed=SEED,
        batch=BATCH,
        arms=list(ARMS),
        warm=frozen["models"],
        windows=windows(),
        files={f: digest(a / f) for f in paths},
        sources={f: digest(HERE / f) for f in CODE},
        primary="On the reverse-order training test, paired MSE of expected outcome change, JEPA minus supervised, over every valid paired root. Average distributions at one and three turn boundaries first. Resample the 88 scheduled matchups 10000 times with seed 94831.",
        secondary="Compare the factorized outcome head to the two original action scores on the same continued network and to each frozen parent. Report ranking, net rescues at 0.032, distinct deals, calibration and log loss. These checks cannot establish playing strength.",
        split="No raw data from forward shards 38 to 49 or reversed shards 87 to 98 during training. The test uses previously unopened reversed shards 88 to 98. Never use campaign validation or confirmation for training.",
        objective="Warm start paired Medium models. Same order and additional heads. Loss weights 0.35 for change likelihood and 0.25 for direction conditional on a change. Correct the pair loss for the extra repetitions of nonzero effects. Retain original latent loss on JEPA only.",
        **schedule(jobs(0), jobs(1)),
    )
    manifest(out, cfg)
    return out, cfg


def verify(a, b, i):
    path = a / ("card-data-0" if b == 0 else "bulk-data-1") / f"{i:03}.npz"
    if b == 0:
        hashes = [
            digest(a / "card-games-0" / f"{n:04}.json.gz")
            for n in range(i * 8, i * 8 + 8)
        ]
    else:
        hashes = [digest(a / "bulk-data-1/settings.json"), str(i)]
    with np.load(path, allow_pickle=False) as d:
        meta = json.loads(str(d["meta"]))
        rows = d["examples"]
        expected = {s for j in jobs(b)[8 * i : 8 * i + 8] for s in j["seeds"]}
        check(
            len(expected) == 32
            and rows.dtype == EXAMPLE
            and 0 < len(rows) == meta["counts"]["examples"]
            and set(rows["deal"]) <= expected,
            "invalid shard membership",
        )
        check(
            len(d["ids"]) == meta["counts"]["states"] and meta["hashes"] == hashes,
            "source mismatch",
        )
        k = int((rows["base"] != rows["action"]).sum())
        changed = int((rows["winner"] != rows["teacher"]).sum())
        check(
            k == meta["counts"].get("pairs", 0)
            and (not b or k == 0)
            and changed == meta["counts"].get("changed_winner", 0),
            "incorrect pair count",
        )
    return dict(
        path=str(path.relative_to(a)),
        sha=digest(path),
        examples=len(rows),
        states=meta["counts"]["states"],
        pairs=k,
        swings=changed,
    )


def stage(a, out, i, follow):
    groups = windows()[i]
    dest = out / "windows" / f"{i:02}"
    for b, j in groups:
        path = a / ("bulk-data-1" if b else "card-data-0") / f"{j:03}.npz"
        if follow and not path.exists():
            print("Waiting for", path.name, b, flush=True)
            while not path.exists():
                time.sleep(45)
    files = [verify(a, b, j) for b, j in groups]
    manifest(dest, dict(plan=digest(out / "settings.json"), index=i, files=files))
    return [a / f["path"] for f in files]
