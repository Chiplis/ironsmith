"""Predict whether an alternative changes the result, then which player benefits."""

import argparse
import json
from pathlib import Path

import numpy as np

from jepa_card_train import files
from jepa_contrast import groups, stats
from jepa_dual import DualRater
from jepa_features import digest
from jepa_race import assets
from jepa_views import Views, evidence
from jepa_worlds import manifest

# Single-seat control, JEPA, race for each view and the joint estimator.
REGIONS = ((0, 2), (2, 4), (4, 7), (7, 9), (9, 11), (11, 14), (14, 18))
MARGIN = 0.032


def sigmoid(x):
    return 1 / (1 + np.exp(-np.clip(x, -50, 50)))


def features(logits):
    x = np.asarray(logits, dtype=float)
    if x.ndim != 3 or x.shape[1:] != (2, 18) or not np.isfinite(x).all():
        raise ValueError("expected pairs of finite logits")
    p = sigmoid(x)
    guide = 0.65 * p[:, :, :4].mean(2) + 0.35 * p[:, :, 4:7].mean(2)
    rival = 0.65 * p[:, :, 7:11].mean(2) + 0.35 * p[:, :, 11:14].mean(2)
    difference = p[:, 1] - p[:, 0]
    moves = np.stack([difference[:, i:j].mean(1) for i, j in REGIONS], axis=1)
    shift = np.arcsinh(moves / 0.06)
    spread = np.arcsinh(difference.std(1) / 0.06)
    uncertainty = 1 - np.abs(2 * p.mean((1, 2)) - 1)
    conflict = np.abs(rival - guide).mean(1)
    # Even terms describe how likely either result is to change. Odd terms
    # describe which line wins, conditional on a change. The two problems
    # use different examples, so a draw or unchanged outcome cannot teach a
    # direction. Swapping continuations exactly negates expected gain.
    even = np.column_stack(
        [
            np.ones(len(x)),
            np.abs(shift),
            spread,
            uncertainty,
            conflict,
            np.abs(shift.mean(1)),
        ]
    )
    odd = np.column_stack(
        [
            shift,
            shift.mean(1) * uncertainty,
            shift.mean(1) * spread,
            np.tanh(shift.mean(1) * 3),
        ]
    )
    return guide, rival, even, odd


def logistic(x, y, penalty):
    if (
        x.ndim != 2
        or y.shape != (len(x),)
        or not len(x)
        or not np.isin(y, [0, 1]).all()
    ):
        raise ValueError("invalid binary data")
    w = np.zeros(x.shape[1])
    ridge = np.diag(np.broadcast_to(penalty, w.shape))
    for _ in range(32):
        p = sigmoid(x @ w)
        gradient = x.T @ (p - y) + ridge @ w
        hessian = (x.T * (p * (1 - p))) @ x + ridge
        step = np.linalg.solve(hessian, gradient)
        w -= step
        if np.max(np.abs(step)) < 1e-8:
            break
    else:
        raise ValueError("logistic fit did not converge")
    return w


def fit(x, y):
    _, _, even, odd = features(x)
    valid = (y == 0) | (np.abs(y) == 1)
    changed = np.abs(y) == 1
    if not np.any(y == 1) or not np.any(y == -1) or not np.any(y == 0):
        raise ValueError("missing outcome class")
    risk = logistic(
        even[valid],
        changed[valid].astype(float),
        np.r_[0.1, np.full(even.shape[1] - 1, 10.0)],
    )
    direction = logistic(odd[changed], (y[changed] > 0).astype(float), 10.0)
    return risk, direction


def predict(x, weights):
    guide, rival, even, odd = features(x)
    risk, direction = weights
    flip = sigmoid(even @ risk)
    gain = flip * np.tanh((odd @ direction) / 2)
    # Preserve guide's reference for comparison with exact terminal states.
    # Bound both orientations symmetrically.
    lo = np.minimum(guide[:, 0], 1 - guide[:, 1])
    hi = np.minimum(guide[:, 1], 1 - guide[:, 0])
    return guide, rival, np.clip(gain, -lo, hi)


def read(root, limit, split):
    if not 1 <= split < limit <= 38:
        raise ValueError("invalid training split")
    folder = root / f"views-{limit}"
    src = json.loads((folder / "settings.json").read_text())
    report = json.loads((folder / "result.json").read_text())
    paths = files(root, 1, limit)
    if (
        src
        != dict(
            schema=1,
            encoder=digest(Path(__file__).with_name("jepa_views.py")),
            assets=assets(),
            models=evidence(root),
            shards=[v for _, v in paths],
        )
        or report["settings"] != digest(folder / "settings.json")
        or len(report["hashes"]) != limit
    ):
        raise ValueError("changed data or encoders")
    mapping = groups(paths, split)
    parts = []
    for j, sha in enumerate(report["hashes"]):
        path = folder / f"{j:03}.npz"
        if sha != digest(path):
            raise ValueError("changed logits")
        with np.load(path, allow_pickle=False) as f:
            part = {k: f[k] for k in f.files}
        indices, matchups = zip(*(mapping[s] for s in part["deal"]))
        if (
            set(indices) != {j}
            or not np.isin(part["y"], [0, 0.5, 1]).all()
            or not np.isin(part["depth"], [1, 3]).all()
            or not np.isin(part["seat"], [0, 1]).all()
        ):
            raise ValueError("invalid paired example")
        part.update(group=matchups, fit=np.full(len(matchups), j < split))
        parts.append(part)
    data = {k: np.concatenate([p[k] for p in parts]) for k in parts[0]}
    if len(data["deal"]) != report["pairs"]:
        raise ValueError("missing pairs")
    return data, digest(folder / "result.json")


def evaluate(y, pred, control, group):
    result = stats(y, pred, control, group)
    picked = pred >= MARGIN
    # A single leaf from the training rollout is not a playing-strength
    # benchmark. The gain estimate clusters every choice from both decks.
    change = y * (picked.astype(float) - (control >= MARGIN))
    ids = np.unique(group, return_inverse=True)[1].reshape(-1)
    total = np.bincount(ids, weights=change)
    draws = np.random.default_rng(9221).integers(len(total), size=(5000, len(total)))
    interval = np.quantile(total[draws].sum(1), [0.025, 0.975])
    return dict(
        **result,
        recommended=int(picked.sum()),
        rescued=int((picked & (y == 1)).sum()),
        lost=int((picked & (y == -1)).sum()),
        net=float(y[picked].sum()),
        net_vs_guide=float(change.sum()),
        net_vs_guide95=interval.tolist(),
    )


def train(root, out, limit=38, split=24):
    data, data_sha = read(root, limit, split)
    config = dict(
        schema=1,
        data=data_sha,
        split=split,
        limit=limit,
        assets=assets(),
        models=evidence(root),
        encoder=digest(Path(__file__).with_name("jepa_views.py")),
        code=digest(__file__),
        margin=MARGIN,
    )
    manifest(out, config)
    x, y = data["x"], data["y"][:, 1] - data["y"][:, 0]
    m = data["fit"]
    weights = fit(x[m], y[m])
    guide, rival, gain = predict(x, weights)
    delta = guide[:, 1] - guide[:, 0]
    joint = sigmoid(x[:, :, 14:]).mean(-1)
    candidates = dict(
        guide=delta,
        mirror=(delta + rival[:, 1] - rival[:, 0]) / 2,
        opposed=joint[:, 1] - joint[:, 0],
        reversal=gain,
    )
    report = dict(
        fit_rows=int(m.sum()),
        fit_deals=len(np.unique(data["deal"][m])),
        fit_matchups=len(np.unique(data["group"][m])),
        held={},
    )
    for depth in (1, 3):
        ix = ~m & (data["depth"] == depth)
        info = dict(
            rows=int(ix.sum()),
            deals=len(np.unique(data["deal"][ix])),
            matchups=len(np.unique(data["group"][ix])),
            rescues=int((y[ix] == 1).sum()),
            harms=int((y[ix] == -1).sum()),
        )
        info["results"] = {
            k: evaluate(y[ix], v[ix], delta[ix], data["group"][ix])
            for k, v in candidates.items()
        }
        report["held"][depth] = info
        print(depth, info["rows"], info["rescues"], info["harms"], flush=True)
        for k, result in info["results"].items():
            print(k, result, flush=True)
    checkpoint = out / "reversal.json"
    checkpoint.write_text(
        json.dumps(
            dict(
                config=config, risk=weights[0].tolist(), direction=weights[1].tolist()
            ),
            indent=2,
        )
        + "\n"
    )
    report["sha256"] = digest(checkpoint)
    (out / "result.json").write_text(json.dumps(report, indent=2) + "\n")


class Reversal:
    """At play time only the conditioned simulator can supply the second seat."""

    def __init__(self, root, path):
        model = json.loads(path.read_text())
        cfg = model["config"]
        if (
            cfg["schema"] != 1
            or cfg["assets"] != assets()
            or cfg["models"] != evidence(root)
            or cfg["code"] != digest(__file__)
            or cfg["encoder"] != digest(Path(__file__).with_name("jepa_views.py"))
        ):
            raise ValueError("incompatible comparison model")
        self.weights = np.array(model["risk"]), np.array(model["direction"])
        for w, n in zip(self.weights, (12, 10)):
            if w.shape != (n,) or not np.isfinite(w).all():
                raise ValueError("invalid reversal coefficients")
        self.views = Views(root)

    def values(self, states, seat):
        if not states or seat not in (0, 1):
            raise ValueError("missing reference state or invalid seat")
        raw, idx, ends = DualRater.inputs(states, seat)
        if len({states[i]["turn"] for i in idx}) > 1:
            raise ValueError("cannot compare different turn boundaries")
        result = np.empty(len(states))
        for i, value in ends.items():
            result[i] = value
        if idx:
            x = self.views.encode(raw, np.full(len(idx), seat))
            pairs = np.stack([np.broadcast_to(x[0], x.shape), x], 1)
            guide, _, gain = predict(pairs, self.weights)
            # If v115 already terminated there is no aligned nonterminal
            # reference for this comparison. Retain single-state estimates.
            result[idx] = guide[:, 1] if 0 in ends else guide[:, 0] + gain
        return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--limit", type=int, default=38)
    parser.add_argument("--split", type=int, default=24)
    train(**vars(parser.parse_args()))
