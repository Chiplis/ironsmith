"""Fit a land ranker on Foundations only and score disjoint drafts by set."""

import argparse
import json
from pathlib import Path
import subprocess
import numpy as np
from scipy.optimize import minimize
from scipy.special import logsumexp


def load(source, encoded):
    observations = json.loads(source.read_text())["rows"]
    data = []
    last = -1
    for line in encoded.read_text().splitlines():
        i, items, dual = json.loads(line)
        if not last < i < len(observations):
            raise ValueError("misaligned replay")
        last = i
        _, held, board, options, y, draft, t = observations[i]
        if not (
            len(items) == len(options) >= 2
            and 0 <= y < len(items)
            and set(options) <= set(held)
            and len(board) <= 3
        ):
            raise ValueError("invalid candidate list")
        rows, prior = zip(*items)
        data.append((rows, prior, y, draft, dual, t))
    if not data:
        raise ValueError("no valid menus")
    return data


def pack(data):
    n = len(data)
    m = max(len(r[0]) for r in data)
    x = np.zeros((n, m, 18))
    prior = np.full((n, m), -np.inf)
    for i, (rows, p, *_) in enumerate(data):
        x[i, : len(rows)] = rows
        prior[i, : len(rows)] = p
    return x, prior, np.array([r[2] for r in data]), np.array([r[3] for r in data])


def objective(w, x, prior, y, l2):
    logits = x @ w
    logits[~np.isfinite(prior)] = -np.inf
    z = logsumexp(logits, axis=1)
    loss = (z - logits[np.arange(len(y)), y]).mean()
    err = np.exp(logits - z[:, None])
    err[np.arange(len(y)), y] -= 1
    grad = np.einsum("nm,nmd->d", err, x) / len(y)
    return loss + l2 * (w @ w) / 2, grad + l2 * w


def learn(data):
    x, prior, y, _ = pack(data)
    fit = minimize(
        objective,
        np.zeros(18),
        args=(x, prior, y, 0.002),
        method="L-BFGS-B",
        jac=True,
        options=dict(gtol=1e-7, maxiter=200),
    )
    if not fit.success:
        raise RuntimeError(fit.message)
    return fit.x.astype(np.float32)


def credit(score, y, prior=None):
    winners = score == score.max(axis=1, keepdims=True)
    if prior is not None:
        secondary = np.where(winners, prior, -np.inf)
        winners &= secondary == secondary.max(axis=1, keepdims=True)
    return winners[np.arange(len(y)), y] / winners.sum(axis=1)


def interval(change, draft, seed=111103):
    unique, keys = np.unique(draft, return_inverse=True)
    size = np.bincount(keys)
    total = np.bincount(keys, weights=change)
    rng = np.random.default_rng(seed)
    values = []
    for _ in range(20):
        sample = rng.integers(len(unique), size=(100, len(unique)))
        values.extend(total[sample].sum(axis=1) / size[sample].sum(axis=1))
    return np.quantile(values, [0.025, 0.975]).tolist()


def assess(data, w):
    x, prior, y, draft = pack(data)
    scores = (x.astype(np.float32) * w).cumsum(axis=-1)[:, :, -1]
    scores[~np.isfinite(prior)] = -np.inf
    old = credit(prior, y)
    new = credit(scores, y, prior)
    loss = objective(w, x, prior, y, 0.0)[0]
    return dict(
        n=len(y),
        drafts=len(set(draft)),
        base=old.mean(),
        learned=new.mean(),
        delta=(new - old).mean(),
        interval=interval(new - old, draft),
        loss=loss,
    )


def run(root, binary, base, out):
    out.mkdir(exist_ok=True)

    def examples(code):
        file = root / (code + ".json")
        cache = out / (code + ".jsonl")
        if binary:
            with cache.open("w") as f:
                subprocess.run([binary, "land-rows", file], stdout=f, check=True)
        return load(file, cache)

    fdn = examples("FDN")
    fit = [row for row in fdn if row[3] % 5]
    test = [row for row in fdn if not row[3] % 5]
    w = learn(fit)
    report = dict(fit=len(fit), drafts=len(set(r[3] for r in fit)), sets={})
    checks = []
    for rows, *_ in fit:
        for x in rows:
            if x not in [e[0] for e in checks]:
                checks.append([x, float(w @ np.asarray(x, np.float32))])
            if len(checks) == 8:
                break
        if len(checks) == 8:
            break
    for code in ["FDN", "DSK", "BLB"]:
        data = test if code == "FDN" else examples(code)
        group = report["sets"][code] = dict(all=assess(data, w))
        for name, part in [
            ("dual", [r for r in data if r[4]]),
            ("single", [r for r in data if not r[4]]),
            ("first", [r for r in data if r[5] == 1]),
        ]:
            if len(part) >= 20:
                group[name] = assess(part, w)
        print(code, group["all"], flush=True)
    model = json.loads(base.read_text())
    for search in [False, True]:
        model["land_choice"] = dict(
            schema="ironsmith-land-choice-v1",
            weights=w.tolist(),
            checks=checks,
            search=search,
        )
        (out / ("search.json" if search else "play.json")).write_text(
            json.dumps(model, separators=(",", ":"), allow_nan=False)
        )
    (out / "metrics.json").write_text(json.dumps(report, indent=2, allow_nan=False))


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("root", type=Path)
    p.add_argument("base", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--binary")
    args = p.parse_args()
    run(args.root, args.binary, args.base, args.out)
