"""Fit a conservative first-seven veto from controlled training games.

Use only actor-visible features on hands the development rule would reject
and the baseline would keep. A tie between final outcomes contributes zero.
Both the ordinary baseline and the extra veto must be frozen before collection.
"""

from collections import Counter
from pathlib import Path
import json, argparse, hashlib

# Keep the regression small. Land count, play, land/play interaction,
# cheap plays, stranded colors, draw, and early threats. The unscaled
# source counts can otherwise dominate the binary land indicators.
SCALE = {
    1: 1.0,
    2: 1.0,
    3: 1.0,
    4: 1.0,
    5: 1.0,
    8: 1.0,
    9: 1.0,
    10: 1.0,
    13: 0.5,
    20: 0.5,
    21: 0.5,
    22: 0.5,
    23: 0.5,
    25: 0.5,
    27: 1.0,
}


def check_features(x, seat):
    if (
        len(x) != 32
        or any(type(n) != int or n < 0 or n > 7 for n in x)
        or sum(x[:8]) != 1
        or x[8] != int(seat == 0)
    ):
        raise ValueError("invalid actor first-seven observation")


def collect(rows, games, pair, requests):
    chosen = {}
    counts = Counter()
    for r, (seed, s, probe) in zip(rows, requests, strict=True):
        if (
            probe != 0
            or r["seat"] != s
            or s != seed % 2
            or r["seed"] != seed
            or set(r) != {"seed", "seat", "redraw", "features"}
            or len(r["redraw"]) != 2
            or any(type(b) != bool for b in r["redraw"])
            or r["redraw"] == [True, False]
        ):
            raise ValueError("incorrect opening screen")
        check_features(r["features"], s)
        if r["redraw"] == [False, True]:
            chosen.setdefault(s, r)
            counts[s] += 1
    it = iter(games)
    samples = []
    for seat, r in sorted(chosen.items()):
        pair_games = []
        for arm, redraw in [(2, False), (seat, True)]:
            g = next(it, None)
            if (
                g is None
                or g["seat"] != arm
                or g["pair"] != pair
                or g["seed"] != r["seed"]
                or g["probe"] != 0
                or g["error"] is not None
                or type(g["winner"]) != int
                or g["winner"] not in [0, 1]
                or bool(g["events"][seat].get("mulligans", 0)) != redraw
            ):
                raise ValueError("unexpected trial, failed game or unverified outcome")
            pair_games.append(g)
        a, b = pair_games
        if a["events"][1 - seat].get("mulligans", 0) != b["events"][1 - seat].get(
            "mulligans", 0
        ):
            raise ValueError("opponent opening changed")
        samples.append(
            (
                r["features"],
                int(b["winner"] == seat) - int(a["winner"] == seat),
                counts[seat],
            )
        )
    if next(it, None) is not None:
        raise ValueError("extra training game")
    return samples


def fit(samples):
    import numpy as np

    if not samples:
        raise ValueError("need training samples")
    X = np.array(
        [[1.0, *[x[i] * s for i, s in SCALE.items()]] for x, _, _ in samples],
        dtype=float,
    )
    y = np.array([y for _, y, _ in samples], dtype=float)
    # Estimate the difference per random deal. Weight by the number
    # of eligible disagreements in the corresponding equal-size stratum.
    w = np.array([k for _, _, k in samples], dtype=float)
    if (np.abs(y) > 1).any() or (w <= 0).any():
        raise ValueError("invalid reward or weight")
    w /= w.mean()
    reg = np.eye(X.shape[1]) * 12.0
    reg[0, 0] = 3.0
    b = np.linalg.solve(X.T @ (w[:, None] * X) + reg, X.T @ (y * w))
    weights = [0.0] * 32
    for (i, s), coef in zip(SCALE.items(), b[1:], strict=True):
        weights[i] = round(float(coef * s), 9)
    return dict(
        schema="redraw-difference-v1", weights=weights, bias=round(float(b[0]), 9)
    )


def value(head, x):
    z = head["bias"]
    for a, b in zip(head["weights"], x, strict=True):
        z += a * b
    return z


def read(f):
    return json.loads(Path(f).read_bytes())


def digest(f):
    return hashlib.sha256(Path(f).read_bytes()).hexdigest()


def train(root):
    practice = root / "practice"
    plan = read(practice / "manifest.json")
    decks = read(root / "practice.json")["decks"]
    keys = {tuple(sorted(d["main"].items())) for d in decks}
    if len(keys) != len(decks) or any(
        d["split"] != "train" or sum(d["main"].values()) != 60 for d in decks
    ):
        raise ValueError("need unique training lists")
    for f in ["db", "legacy", "fresh", "pauper-pool"]:
        if any(
            tuple(sorted(d["main"].items())) in keys
            for d in read(root / f"{f}.json")["decks"]
        ):
            raise ValueError("evaluation list in training")
    if plan["hashes"] != [read(root / "workers.json")["fit"]] + [
        digest(root / f) for f in ["practice.json", "v82.json", "v83.json"]
    ]:
        raise ValueError("unrecognized training inputs")
    old = read(root / "v82.json")
    new = read(root / "v83.json")
    if (
        new != dict(old, opening="development-v1", outcome_version=83)
        or "redraw_value" in new
    ):
        raise ValueError("unexpected policy change")
    samples = []
    for i, (pilot, j, requests) in zip(range(len(decks)), plan["rows"], strict=True):
        if (
            i != pilot
            or i == j
            or not 0 <= j < len(decks)
            or decks[i]["format"] != decks[j]["format"]
            or requests != [[840000000 + i * 100 + s, s % 2, 0] for s in range(40)]
        ):
            raise ValueError("invalid or incomplete training schedule")
        samples.extend(
            collect(
                read(practice / f"{i}.screen"),
                read(practice / f"{i}.games"),
                [i, j],
                requests,
            )
        )
    stats = dict(
        lists=len(decks),
        hands=40 * len(decks),
        deals=len(samples),
        gains=sum(y > 0 for _, y, _ in samples),
        losses=sum(y < 0 for _, y, _ in samples),
        changed=sum(k for _, _, k in samples),
    )
    return dict(new, outcome_version=84, redraw_value=fit(samples)), stats


if __name__ == "__main__":
    cli = argparse.ArgumentParser()
    cli.add_argument("root", type=Path)
    cli.add_argument("out", type=Path)
    a = cli.parse_args()
    checkpoint, stats = train(a.root)
    with a.out.open("x") as f:
        json.dump(checkpoint, f, sort_keys=True)
    print(json.dumps(stats))
