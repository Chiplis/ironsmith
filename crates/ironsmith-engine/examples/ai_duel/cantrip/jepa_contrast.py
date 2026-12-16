"""Learn a paired correction to guide-long from matched v115 continuations."""

import argparse
import json
from pathlib import Path

import numpy as np
import torch

from jepa_advantage import points
from jepa_card_train import files
from jepa_deltas import jobs
from jepa_features import digest
from jepa_leaf_pairs import Leaves, hashes
from jepa_worlds import manifest

PENALTIES = (0.025, 0.1, 0.4, 1.6, 6.4, 25.6)
# Columns are probabilities, logits, position/race embeddings, card embedding.
BLOCKS = {
    "scores": (0, 8, 16),
    "no_card": (0, 8, 16, 240),
    "all": (0, 8, 16, 240, None),
}


def transform(x):
    x = np.asarray(x, np.float64)
    if x.shape[-1] <= 232 or not np.isfinite(x).all():
        raise ValueError("bad leaf vectors")
    probs = 1 / (1 + np.exp(-x[..., :8].clip(-60, 60)))
    base = 0.65 * probs[..., :4].mean(-1) + 0.35 * probs[..., 4:7].mean(-1)
    return base, np.concatenate([probs, x], -1)


def differences(x):
    base, features = transform(x)
    return base, features[:, 1] - features[:, 0]


def normalize(dx, kind):
    # One regularization scale per encoder. Wide embeddings should not get
    # a larger prior just because they have more dimensions.
    widths = BLOCKS[kind]
    if kind == "no_card":
        dx = dx.copy()
        dx[:, [7, 15]] = 0
    scale = np.zeros(dx.shape[1])
    for a, b in zip(widths, widths[1:]):
        size = np.mean(np.sum(dx[:, a:b] ** 2, axis=1))
        if size > 1e-12:
            scale[a:b] = 1 / np.sqrt(size)
    if kind == "no_card":
        scale[[7, 15]] = 0
    return scale


def fit(dx, residual, kind):
    scale = normalize(dx, kind)
    use = scale > 0
    z = dx[:, use] * scale[use]
    cov = z.T @ z / len(z)
    rhs = z.T @ residual / len(z)
    # The regression has no intercept. Reversing a pair reverses the
    # prediction, and matching observations imply exactly zero gain.
    lam, vec = np.linalg.eigh(cov)
    w = vec @ (
        (vec.T @ rhs)[:, None] / (np.maximum(lam, 0)[:, None] + np.array(PENALTIES))
    )
    weights = np.zeros((dx.shape[1], len(PENALTIES)))
    weights[use] = w * scale[use, None]
    return weights


def apply(base, dx, w):
    # Retain the guide's absolute reference. Bound both orientations so the
    # signed advantage remains antisymmetric even at a probability boundary.
    left, right = base.T
    correction = (dx @ w).clip(-0.18, 0.18)
    if correction.ndim == 2:
        left, right = left[:, None], right[:, None]
    correction = np.clip(
        correction, -np.minimum(right, 1 - left), np.minimum(1 - right, left)
    )
    return right - left + correction


def choose(base, dx, y, group, kind):
    delta = base[:, 1] - base[:, 0]
    # Groups are whole unordered deck matchups. Do not share either seat,
    # another horizon or a different game with the same matchup across folds.
    folds = np.unique(group, return_inverse=True)[1].reshape(-1) % 4
    if len(np.unique(folds)) != 4:
        raise ValueError("too few fitting matchups")
    predictions = np.zeros((len(y), len(PENALTIES)))
    for i in range(4):
        fit_ids = folds != i
        w = fit(dx[fit_ids], (y - delta)[fit_ids], kind)
        predictions[~fit_ids] = apply(base[~fit_ids], dx[~fit_ids], w)
    scores = np.mean((predictions - y[:, None]) ** 2, axis=0)
    index = int(np.argmin(scores))
    return fit(dx, y - delta, kind)[:, index], dict(
        penalty=PENALTIES[index], cv_mse=scores.tolist()
    )


def stats(y, pred, control, group):
    # Resample complete matchups including every decision and both horizons.
    idx = np.unique(group, return_inverse=True)[1].reshape(-1)
    err = (pred - y) ** 2
    diff = np.bincount(idx, weights=err - (control - y) ** 2)
    count = np.bincount(idx)
    draws = np.random.default_rng(1572).integers(len(diff), size=(5000, len(diff)))
    change = diff[draws].sum(axis=1) / count[draws].sum(axis=1)
    hit = (pred * y) > 0
    return dict(
        mse=float(err.mean()),
        mse_difference=float(diff.sum() / len(y)),
        difference95=np.quantile(change, [0.025, 0.975]).tolist(),
        rescued_ranked=int(hit[y > 0].sum()),
        harms_ranked=int(hit[y < 0].sum()),
        ranked=int(hit.sum()),
        ties=int(((pred == 0) & (y != 0)).sum()),
    )


def groups(paths, split):
    schedule = jobs(0)
    pairs = {}
    ids = {}
    for j in range(len(paths)):
        role = "fit" if j < split else "check"
        for job in schedule[j * 8 : (j + 1) * 8]:
            key = tuple(sorted(job["pair"]))
            if pairs.setdefault(key, role) != role:
                raise ValueError("matchup occurs in both fit and check")
            for s in job["seeds"]:
                if s in ids:
                    raise ValueError("duplicate game")
                ids[s] = (j, key)
    table = {k: i for i, k in enumerate(sorted(pairs))}
    return {s: (j, table[key]) for s, (j, key) in ids.items()}


def read(root, folder, split):
    cfg = json.loads((folder / "settings.json").read_text())
    meta = json.loads((folder / "result.json").read_text())
    total = len(cfg["shards"])
    if not cfg["start"] < split < total or cfg["schema"] != 1:
        raise ValueError("invalid held-out range")
    paths = files(root, 1, total)
    if meta["settings"] != digest(folder / "settings.json") or cfg["shards"] != [
        v for _, v in paths
    ]:
        raise ValueError("invalid training data")
    encoders = hashes(root, cfg["model"])
    if any(cfg[k] != v for k, v in encoders.items()):
        raise ValueError("encoder mismatch")
    mapping = groups(paths, split)
    bins = []
    for j in range(cfg["start"], total):
        path = folder / f"{j:03}.npz"
        if digest(path) != meta["files"][path.name]:
            raise ValueError("changed features")
        with np.load(path, allow_pickle=False) as f:
            data = {k: f[k] for k in f.files}
        src, g = zip(*(mapping[s] for s in data["deal"]))
        if set(src) != {j} or not np.isin(data["outcome"], [-1, -0.5, 0, 0.5, 1]).all():
            raise ValueError("wrong deal or label")
        data.update(group=np.array(g), fit=np.full(len(g), j < split))
        bins.append(data)
    return encoders, {k: np.concatenate([d[k] for d in bins]) for k in bins[0]}


def train(root, folder, out, split):
    torch.set_num_threads(1)
    encoders, data = read(root, folder, split)
    manifest(
        out,
        dict(
            schema=1,
            encoders=encoders,
            split=split,
            code=digest(__file__),
            data=digest(folder / "result.json"),
        ),
    )
    y, g, m = data["outcome"], data["group"], data["fit"]
    base, dx = differences(data["x"])
    delta = base[:, 1] - base[:, 0]

    def counts(mask):
        return dict(
            deals=len(np.unique(data["deal"][mask])),
            matchups=len(np.unique(g[mask])),
            rows=int(mask.sum()),
            rescues=int((y[mask] > 0).sum()),
            harms=int((y[mask] < 0).sum()),
        )

    report = dict(fit=counts(m), held=counts(~m), results={})

    def evaluate(pred):
        return stats(y[~m], pred[~m], delta[~m], g[~m])

    report["results"]["guide"] = evaluate(delta)
    report["results"]["card"] = evaluate(dx[:, 7])
    report["results"]["position_only"] = evaluate(dx[:, :4].mean(1))
    for kind in BLOCKS:
        w, cv = choose(base[m], dx[m], y[m], g[m], kind)
        pred = apply(base, dx, w)
        report["results"][kind] = dict(**cv, **evaluate(pred))
        if kind == "no_card":
            no_card = pred
        if kind == "all":
            mask = ~m
            report["relative_to_no_card"] = stats(
                y[mask], pred[mask], no_card[mask], g[mask]
            )
            for h in (1, 3):
                subset = mask & (data["depth"] == h)
                if subset.any():
                    report[f"depth_{h}"] = dict(
                        **counts(subset),
                        **stats(y[subset], pred[subset], delta[subset], g[subset]),
                    )
            np.savez(
                out / "contrast.npz",
                weights=w,
                config=json.dumps(encoders, sort_keys=True),
            )
    report["sha256"] = digest(out / "contrast.npz")
    (out / "result.json").write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report, indent=2))


def checkpoint(root, name):
    if not name or name in (".", "..") or Path(name).name != name:
        raise ValueError("invalid comparison checkpoint")
    return root / name / "contrast.npz"


def rate(x, w):
    base, features = transform(x)
    corrected = apply(
        np.column_stack([np.full_like(base, base[0]), base]), features - features[0], w
    )
    return (base[0] + corrected).clip(0, 1)


class Contrast:
    def __init__(self, root, name, transformer):
        with np.load(checkpoint(root, name), allow_pickle=False) as f:
            # Match the weights and vocabulary used for training. The
            # campaign manifest separately pins the complete inference code,
            # including the feature extractor, before a game is played.
            expected = hashes(root, transformer)
            trained = json.loads(str(f["config"]))
            if any(trained.get(k) != v for k, v in expected.items() if k != "sources"):
                raise ValueError("wrong frozen encoders")
            self.weights = f["weights"]
        self.encoder = Leaves(root, transformer)
        if (
            self.weights.shape != (240 + self.encoder.card.value[0].in_features,)
            or not np.isfinite(self.weights).all()
        ):
            raise ValueError("invalid comparison head")

    def values(self, states, seat):
        indices = []
        scores = np.empty(len(states), np.float64)
        for i, state in enumerate(states):
            if "truth" in state or "error" in state:
                raise ValueError("invalid sampled state")
            if "winner" in state:
                scores[i] = points(state["winner"], seat)
            elif state["actor"] == seat:
                indices.append(i)
            else:
                raise ValueError("wrong perspective")
        if indices:
            features = self.encoder.encode(
                [bytes.fromhex(states[i]["x"]) for i in indices], seat
            )
            # A terminal reference has no embedding. Use the original
            # absolute estimates for every nonterminal rival in this case.
            scores[indices] = (
                rate(features, self.weights)
                if indices[0] == 0
                else transform(features)[0]
            )
        return scores


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("folder", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--split", type=int, default=24)
    train(**vars(p.parse_args()))
