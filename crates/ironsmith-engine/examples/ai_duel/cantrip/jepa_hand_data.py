"""Pair two offline views for supervised hand labels on the six training formats only."""

from pathlib import Path
from collections import Counter
import json, sys
import numpy as np
from jepa_boundaries import schedule, MODE, check
from jepa_features import digest, unpack
from jepa_frontier import check as require
from jepa_hand_context import observed, HAND
from jepa_race import assets
from jepa_worlds import manifest, read

MAX = 9
HERE = Path(__file__).resolve().parent


def hands(raw):
    # Isolated from the model. Only the owner view supplies a target.
    d = unpack(raw)
    n, c, v = d["nums"], d["cats"], d["card"]
    seats = n[:, 1:3, 18].argmax(1)
    own = (c[:, :, 0] == HAND) & (c[:, :, 1] == 1) & (d["kind"] == 3)
    result = []
    for b, s in enumerate(seats):
        hand = v[b, own[b]].tolist()
        require(s == b % 2, "seat alignment")
        result.append(
            hand
            if 0 not in hand and len(hand) == round(float(n[b, s + 1, 12] * 8))
            else None
        )
    return result


def target(view, hand):
    if not view["complete"]:
        return "incomplete", None
    if hand is None:
        return "missing", None
    hidden = Counter(hand)
    hidden.subtract(view["known"])
    if min(hidden.values(), default=0) < 0 or sum(hidden.values()) != view["unknown"]:
        return "mismatch", None
    y = np.array([hidden[t] for t in view["names"]], dtype=np.int16)
    if y.sum() != view["unknown"] or (y > view["copies"]).any():
        return "outside", None
    if not y.sum():
        return "empty", None
    if y.sum() > MAX or sum(view["copies"]) <= y.sum():
        return "size", None
    return "scored", y


def dataset(a, subset=None):
    folder = a / "boundaries"
    cfg = json.loads((folder / "settings.json").read_text())
    jobs = cfg["jobs"]
    require(
        jobs == schedule(4)
        and cfg["mode"] == MODE
        and cfg["actor"] == digest(a / "actor-boundary")
        and all(digest(f) == s for f, s in cfg["files"].items()),
        "different training panel",
    )
    jobs = jobs[:subset]
    used = [(i, job) for i, job in enumerate(jobs) if job["fold"] != 1]
    traces = [digest(folder / f"{i:04}.json.gz") for i, _ in used]
    out = a / "hand-data"
    if subset is None:
        manifest(
            out,
            dict(
                boundaries=digest(folder / "settings.json"),
                source=traces,
                assets=assets(),
                limit=MAX,
                files={
                    name: digest(HERE / name)
                    for name in (
                        "jepa_hand_context.py",
                        "jepa_hand_data.py",
                        "jepa_features.py",
                        "jepa_boundaries.py",
                        "jepa_curve.py",
                        "jepa_race.py",
                        "jepa_posterior.py",
                        "network.py",
                    )
                },
            ),
        )
    meta, names, copies, xx, hidden = [], [], [], [], []
    errors = 0
    status = {0: Counter(), 2: Counter()}
    total = 0
    for idx, (i, job) in enumerate(used):
        fold = job["fold"]
        raw, keys = [], []
        for g, seed in zip(read(folder / f"{i:04}.json.gz"), job["seeds"], strict=True):
            check(g, job, seed)
            if "winner" not in g["end"]:
                errors += 1
                continue
            for row in g["turns"]:
                for seat, x in enumerate(row["x"]):
                    raw.append(bytes.fromhex(x))
                    keys.append([i, fold, seed, seat, row["turn"]])
        for start in range(0, len(raw), 256):
            chunk = raw[start : start + 256]
            inputs = observed(chunk)
            labels = hands(chunk)
            for b, view in enumerate(inputs):
                key = keys[start + b]
                require([view["seat"], view["turn"]] == key[3:], "view alignment")
                reason, y = target(view, labels[b ^ 1])
                status[fold][reason] += 1
                m = len(view["names"])
                if not m or not view["complete"]:
                    continue
                width = view["width"]
                meta.append(key + [total, m, int(y is not None)])
                names.append(view["names"])
                copies.append(view["copies"])
                xx.append(view["x"].astype(np.float16))
                hidden.append(y if y is not None else np.zeros(m, dtype=np.int16))
                total += m
        if idx % 50 == 0:
            print(idx, len(used), status, flush=True)
    print(total, status, errors, flush=True)
    if subset is None:
        file = out / "data.npz"
        np.savez(
            file,
            meta=np.array(meta, dtype=np.int64),
            names=np.concatenate(names).astype(np.int32),
            copies=np.concatenate(copies).astype(np.int16),
            x=np.concatenate(xx),
            hidden=np.concatenate(hidden),
        )
        (out / "result.json").write_text(
            json.dumps(
                dict(
                    settings=digest(out / "settings.json"),
                    data=digest(file),
                    states=len(meta),
                    candidates=total,
                    errors=errors,
                    width=width,
                    status=status,
                ),
                indent=2,
            )
            + "\n"
        )


if __name__ == "__main__":
    dataset(Path(sys.argv[1]), int(sys.argv[2]) if len(sys.argv) > 2 else None)
