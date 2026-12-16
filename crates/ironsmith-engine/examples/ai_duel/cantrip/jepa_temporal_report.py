"""Evaluate two forecasts for the same move on the same training continuation."""

import argparse
import json
from pathlib import Path

import numpy as np

from jepa_features import digest
from jepa_reversal import features, read, sigmoid
from jepa_worlds import manifest


def align(data):
    """Keep only decisions with both branches present at both boundaries."""
    tracks = {}
    for i, depth in enumerate(data["depth"]):
        key = tuple(int(data[k][i]) for k in ("deal", "seat", "turn"))
        pair = tracks.setdefault(key, {})
        if depth not in (1, 3) or depth in pair:
            raise ValueError("duplicate or invalid forecast depth")
        pair[depth] = i
    pairs = []
    for pair in tracks.values():
        if 1 not in pair:
            raise ValueError("late forecast without initial observation")
        if 3 in pair:
            pairs.append((pair[1], pair[3]))
    if not pairs:
        raise ValueError("no complete pairs")
    early, late = np.array(pairs).T
    for name in ("y", "group", "fit"):
        if not np.array_equal(data[name][early], data[name][late]):
            raise ValueError("mismatched decision labels or matchup")
    return early, late


def summarize(y, early, late, group, deal, threshold):
    n = len(y)
    gids, ids = np.unique(group, return_inverse=True)
    ids = ids.reshape(-1)
    outcomes = {"near": early, "far": late, "average": (early + late) / 2}
    result = dict(
        decisions=n,
        deals=len(np.unique(deal)),
        matchups=len(gids),
        threshold=threshold,
        possible_rescues=int(sum(y == 1)),
        possible_harms=int(sum(y == -1)),
    )
    for k, v in outcomes.items():
        accept = v >= threshold
        result[k] = dict(
            accepted=int(sum(accept)),
            rescues=int(sum(accept & (y == 1))),
            harms=int(sum(accept & (y == -1))),
            net=float(y[accept].sum()),
            rescued_deals=len(np.unique(deal[accept & (y == 1)])),
            mse=float(np.mean((v - y) ** 2)),
        )
    # Draw whole unordered matchups. Each replicate retains both horizons,
    # all choices and all deals for the matchups it draws.
    draws = np.random.default_rng(80021).integers(len(gids), size=(5000, len(gids)))

    def totals(x):
        return np.bincount(ids, weights=x)[draws].sum(1)

    counts = totals(np.ones(n))
    avg = outcomes["average"]
    for k, v in (("near", early), ("far", late)):
        gain = y * ((avg >= threshold).astype(float) - (v >= threshold))
        diff = (avg - y) ** 2 - (v - y) ** 2
        result["average_vs_" + k] = dict(
            net=float(gain.sum()),
            net95=np.quantile(totals(gain), [0.025, 0.975]).tolist(),
            mse=float(diff.mean()),
            mse95=np.quantile(totals(diff) / counts, [0.025, 0.975]).tolist(),
        )
    return result


def run(root, out):
    data, sha = read(root, 38, 24)
    i, j = align(data)
    manifest(
        out,
        dict(source=sha, code=digest(__file__), split=24, shards=38, bootstrap=5000),
    )
    y = data["y"][i, 1] - data["y"][i, 0]
    guide = features(data["x"])[0]
    position = sigmoid(data["x"][:, :, :4]).mean(2)
    report = dict(
        one_boundary=int((data["depth"] == 1).sum()), both_boundaries=len(i), results={}
    )
    for name, score, margin in (("guide", guide, 0.032), ("position", position, 0.029)):
        delta = score[:, 1] - score[:, 0]
        for tag, ix in (
            ("first", data["fit"][i]),
            ("last", ~data["fit"][i]),
            ("all", np.ones(len(i), dtype=bool)),
        ):
            rows = summarize(
                y[ix],
                delta[i[ix]],
                delta[j[ix]],
                data["group"][i[ix]],
                data["deal"][i[ix]],
                margin,
            )
            report["results"][name + "/" + tag] = rows
            print(
                name,
                tag,
                rows["decisions"],
                [rows[t]["net"] for t in ("near", "far", "average")],
                rows["average_vs_near"]["net95"],
                rows["average_vs_far"]["net95"],
                flush=True,
            )
    (out / "result.json").write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("out", type=Path)
    run(**vars(p.parse_args()))
