"""Learn a compact first-seven model on FDN. Choose a threshold only on BLB.
The held-out set is scored separately. Neither the native feature stream nor
the decision function receives ids, keep labels, future draws or game results.
"""

from pathlib import Path
import json
import numpy as np
import sys


def load(root, code, ext=".rows"):
    rows = list(map(json.loads, (root / (code + ext)).read_text().splitlines()))
    labels = json.loads((root / (code + "-labels.json")).read_bytes())
    if (
        len(rows) != len(labels)
        or not rows
        or any(type(r[0]) != int or r[0] < 0 or r[1] not in (0, 1) for r in labels)
    ):
        raise ValueError("unaligned first-seven data")
    x = np.asarray([r[0] for r in rows], float)
    if (
        x.shape != (len(rows), 32)
        or not np.all(x[:, :8].sum(axis=1) == 1)
        or not np.all(np.isfinite(x))
    ):
        raise ValueError("unexpected feature shape")
    return x, np.array(labels, dtype=int).T, rows


def fit(x, y):
    # Land count is one-hot and includes the intercept. L2 regularization
    # stabilizes sparse extreme hands. No individual card names enter X.
    w = np.zeros(x.shape[1])
    for _ in range(50):
        p = 1 / (1 + np.exp(-(x @ w)))
        grad = x.T @ (p - y) + 2 * w
        h = x.T @ ((p * (1 - p))[:, None] * x) + 2 * np.eye(len(w))
        step = np.linalg.solve(h, grad)
        w -= step
        if np.max(abs(step)) < 1e-9:
            return np.round(w, 9)
    raise ValueError("no convergence")


def stats(y, pred):
    y = np.asarray(y, bool)
    a = np.asarray(pred, bool)
    if a.shape != y.shape or not len(y):
        raise ValueError("invalid predictions")
    keep = int(y.sum())
    mull = len(y) - keep
    tp = int((a & y).sum())
    tn = int((~a & ~y).sum())
    return dict(
        n=len(y),
        kept=keep,
        predicted=int(a.sum()),
        correct=tp + tn,
        correct_kept=tp,
        correct_mull=tn,
        accuracy=(tp + tn) / len(y),
        balanced=(tp / keep + tn / mull) / 2 if keep and mull else None,
    )


def results(x, y, rows, p, cut):
    old = np.array([r[1] for r in rows])
    strict = np.array([r[2] for r in rows])
    new = p >= cut

    def group(ix):
        return {
            name: stats(y[ix], v[ix])
            for name, v in [
                ("always_keep", np.ones(len(y), bool)),
                ("london", old),
                ("curve", strict),
                ("model", new),
            ]
        }

    return dict(
        all=group(np.arange(len(y))),
        play=group(x[:, 8] == 1),
        draw=group(x[:, 8] == 0),
        by_lands={i: group(x[:, i] == 1) for i in range(8) if np.any(x[:, i])},
        brier=float(np.mean((p - y) ** 2)),
    )


def train(root):
    x, (_, y), _ = load(root, "FDN")
    w = fit(x, y)
    x, (_, y), rows = load(root, "BLB")
    p = 1 / (1 + np.exp(-(x @ w)))
    # Predefined grid. Highest agreement, ties prefer the neutral threshold.
    cut = max(
        [i / 100 for i in range(30, 71)],
        key=lambda c: ((y == (p >= c)).sum(), -abs(c - 0.5)),
    )
    return dict(
        schema="first-seven-v1", weights=w.tolist(), threshold=cut, veto_only=False
    ), results(x, y, rows, p, cut)


if __name__ == "__main__":
    root = Path(sys.argv[1])
    head, dev = train(root)
    baseline = json.loads((root / "v73.json").read_bytes())
    for i, veto in [(74, False), (75, True)]:
        (root / f"v{i}.json").write_text(
            json.dumps(
                dict(
                    baseline,
                    outcome_version=i,
                    human_opening=dict(head, veto_only=veto),
                ),
                separators=(",", ":"),
            )
        )
    (root / "validation.json").write_text(json.dumps(dev, sort_keys=True, indent=2))
    print(head["threshold"], dev["all"])
