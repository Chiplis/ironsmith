"""Align same-seat continuations of a training deal by absolute turn boundary."""

import argparse
from collections import defaultdict
from itertools import combinations
import json
from pathlib import Path

import numpy as np
import torch

from jepa_card_train import files, load
from jepa_contrast import groups
from jepa_features import digest
from jepa_race import assets, race
from jepa_worlds import manifest
from network import dataset

LIMIT, SPLIT = 38, 24


def layout(examples):
    """Link only to a boundary on the same deal and in the acting perspective."""
    b = examples[examples["action"] < 0]
    roots = examples[examples["action"] != examples["base"]]
    if (
        not len(b)
        or not len(roots)
        or (b["base"] != -1).any()
        or (b["state"] < 0).any()
    ):
        raise ValueError("missing training rows")
    if (
        not np.isin(examples["seat"], [0, 1]).all()
        or not np.isin(
            np.column_stack([examples["teacher"], examples["winner"]]), [0, 0.5, 1]
        ).all()
    ):
        raise ValueError("invalid training labels")
    ids, first, inverse = np.unique(b["state"], return_index=True, return_inverse=True)
    inverse = inverse.reshape(-1)
    seats = b["seat"][first]
    if not np.array_equal(seats[inverse], b["seat"]):
        raise ValueError("inconsistent position seat")
    by_turn = defaultdict(list)
    links = set()
    for i, r in enumerate(b):
        k = tuple(int(r[s]) for s in ("deal", "seat", "turn"))
        by_turn[k].append(i)
        links.add((*k, int(r["state"]), float(r["winner"])))

    def targets(rows, name, label):
        targets = rows[name]
        if targets.shape != (len(rows), 2) or (targets < -1).any():
            raise ValueError("bad boundary id")
        for t, r in zip(targets, rows):
            for col, step in enumerate((1, 3)):
                if (
                    t[col] >= 0
                    and (
                        int(r["deal"]),
                        int(r["seat"]),
                        int(r["turn"]) + step,
                        int(t[col]),
                        float(r[label]),
                    )
                    not in links
                ):
                    raise ValueError("crossed trajectory, outcome or perspective")
        return np.where(targets < 0, -1, np.searchsorted(ids, targets)).astype(np.int32)

    pairs = np.asarray(
        [
            (i, j)
            for rows in by_turn.values()
            for i, j in combinations(rows, 2)
            if inverse[i] != inverse[j]
        ],
        dtype=np.int32,
    ).reshape(-1, 2)
    if not len(pairs):
        raise ValueError("no different continuations")
    left = targets(roots, "reference", "teacher")
    right = targets(roots, "future", "winner")
    queries = np.stack([left, right], axis=-1)
    return (
        ids,
        seats,
        dict(
            state=inverse.astype(np.int32),
            future=targets(b, "future", "winner"),
            y=b["winner"],
            pairs=pairs,
            deal=b["deal"],
            seat=b["seat"],
            turn=b["turn"],
            queries=queries,
            root_deal=roots["deal"],
            root_turn=roots["turn"],
            root_seat=roots["seat"],
            outcome=roots["winner"] - roots["teacher"],
        ),
    )


def features(shard, ids, seats):
    blob, offsets = shard["blob"], shard["offsets"]
    if ids.max() >= len(offsets) - 1:
        raise ValueError("invalid boundary index")
    parts = []
    for start in range(0, len(ids), 128):
        indices = ids[start : start + 128]
        decoded = dataset.decode(blob, offsets, indices)
        if not np.array_equal(
            decoded["nums"][:, 1:3, 18].argmax(1), seats[start : start + len(indices)]
        ):
            raise ValueError("wrong seat in boundary encoding")
        raw = [bytes(blob[offsets[i] : offsets[i + 1]]) for i in indices]
        parts.append(race(raw))
    return np.concatenate(parts)


def extract(root, out):
    torch.set_num_threads(1)
    paths = files(root, 1, LIMIT)
    mapping = groups(paths, SPLIT)
    meta = dict(
        schema=1,
        assets=assets(),
        shards=[sha for path, sha in paths],
        split=SPLIT,
        code={
            n: digest(Path(__file__).with_name(n))
            for n in (
                "jepa_siblings.py",
                "jepa_position.py",
                "jepa_race.py",
                "jepa_features.py",
                "jepa_card_train.py",
                "jepa_contrast.py",
            )
        },
    )
    manifest(out, meta)
    parts = []
    for j, (path, _) in enumerate(paths):
        dest = out / f"{j:03}.npz"
        if not dest.exists():
            shard = load(path)
            ids, seats, part = layout(shard["examples"])
            part["x"] = features(shard, ids, seats)
            del shard
            tmp = dest.with_suffix(".tmp.npz")
            np.savez(tmp, **part)
            tmp.replace(dest)
        with np.load(dest, allow_pickle=False) as f:
            if any(
                mapping[d][0] != j
                for k in ("deal", "root_deal")
                for d in np.unique(f[k])
            ):
                raise ValueError("wrong deal in shard")
            pair = f["pairs"]
            y = f["y"][pair]
            future = f["future"][pair]
            roots = f["queries"]
            row = dict(
                sha=digest(dest),
                states=len(f["x"]),
                boundaries=len(f["y"]),
                pairs=len(pair),
                different=int(np.sum(y[:, 0] != y[:, 1])),
                linked=int((future >= 0).all(1).sum()),
                roots=len(roots),
                early=int((roots[:, 0] >= 0).all(1).sum()),
                late=int((roots[:, 1] >= 0).all(1).sum()),
            )
        parts.append(row)
        print(j, row["pairs"], row["different"], row["linked"], flush=True)
    report = dict(settings=digest(out / "settings.json"), parts=parts)
    for k, rows in (("fit", parts[:SPLIT]), ("check", parts[SPLIT:])):
        report[k] = {
            name: sum(x[name] for x in rows) for name in rows[0] if name != "sha"
        }
        print(k, report[k])
    (out / "result.json").write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("out", type=Path)
    extract(**vars(p.parse_args()))
