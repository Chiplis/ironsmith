"""Recompute hand probabilities from physical card counts and archived rate vectors."""

import sys, math, json, hashlib
from pathlib import Path
import numpy as np


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def require(condition, message):
    if not condition:
        raise ValueError(message)


def audit(a):
    out = a / "hand-mixture"
    read = lambda f: json.loads((out / f).read_text())
    cfg = read("settings.json")
    lock = read("freeze/settings.json")
    check = read("check/settings.json")
    res = read("result.json")
    require(all(sha(a / k) == h for k, h in cfg["inputs"].items()), "changed input")
    require(
        sha(out / "settings.json") == lock["settings"]
        and sha(out / "freeze/settings.json") == check["lock"]
        and sha(out / "check/settings.json") == res["plan"],
        "broken lock",
    )
    require(
        sha(out / "scores.npz") == res["evidence"] and res["inputs"] == lock["models"],
        "changed scores",
    )
    require(
        all(sha(out / (k + ".pt")) == h for k, h in lock["models"].items()),
        "changed model",
    )
    require(
        all(
            len({v[k] for v in lock["training"].values()}) == 1
            for k in ("init", "order")
        ),
        "unpaired",
    )
    pred = np.load(out / "scores.npz")
    raw = np.load(a / "hand-data/data.npz")
    old = np.load(a / "hand-study/scores.npz")
    for key in ("meta", "ids", "history", "groups", "formats"):
        require(np.array_equal(pred[key], old[key]), "changed " + key)
    meta = pred["meta"]
    n = len(meta)
    require(
        n == 7318
        and (meta[:, 1] == 2).all()
        and np.array_equal(meta, raw["meta"][pred["ids"]]),
        "check rows",
    )
    idx = np.concatenate([np.arange(row[5], row[5] + row[6]) for row in meta])
    copies = raw["copies"][idx].astype(int)
    h = raw["hidden"][idx].astype(int)
    g = np.repeat(np.arange(n), meta[:, 6])
    multi = np.bincount(
        g, weights=[math.log(math.comb(x, y)) for x, y in zip(copies, h, strict=True)]
    )
    length = np.bincount(g, weights=h)
    times = np.repeat(g, h)
    nodes, quad = np.polynomial.laguerre.laggauss(96)
    err, rate_error = {}, None
    first = {}
    for arm in ("pooled", "mixture", "collapsed"):
        rates = pred[arm + "_rates"].astype(float)
        p = pred[arm + "_prob"].astype(float)
        require(
            rates.shape == (len(g), p.shape[1])
            and len(p) == n
            and np.max(abs(p.sum(1) - 1)) < 2e-7
            and (p > 0).all(),
            "invalid probabilities",
        )
        require((rates >= 0.05).all() and (rates <= 20.0).all(), "native range")
        prob = np.zeros(n)
        first[arm] = np.zeros(len(g))
        for r, gate in zip(rates.T, p.T, strict=True):
            # Integrate over the time to the first unchosen physical card.
            other = np.bincount(g, weights=r * (copies - h))
            rel = np.repeat(r, h) / other[times]
            first[arm] += gate[g] * copies * r / np.bincount(g, weights=r * copies)[g]
            total = np.zeros(n)
            for t, w in zip(nodes, quad, strict=True):
                total += w * np.exp(
                    np.bincount(times, weights=np.log(-np.expm1(-rel * t)))
                )
            prob += gate * total
        ll = np.log(prob) + multi
        err[arm] = float(np.max(abs(pred[arm] - ll)))
        require(
            err[arm] < 1e-5 and abs(pred[arm].mean() - res["scores"][arm]) < 1e-10,
            "wrong probability",
        )
    rate_error = float(abs(first["mixture"] - first["collapsed"]).max())
    require(rate_error < 1e-6, "changed first draw")
    groups = pred["groups"]
    _, j = np.unique(groups, return_inverse=True)
    require(len(set(groups)) == 36, "wrong groups")
    delta = pred["mixture"] - pred["pooled"]
    draws = np.random.default_rng(260412).choice(36, size=(12000, 36))
    count = np.bincount(j)
    total = np.bincount(j, weights=delta)
    direct = total[draws].sum(1) / count[draws].sum(1)
    require(
        np.allclose(
            np.percentile(direct, [2.5, 97.5]),
            res["primary"]["interval95"],
            rtol=0,
            atol=1e-12,
        )
        and abs(delta.mean() - res["primary"]["mean"]) < 1e-12,
        "wrong contrast",
    )
    report = dict(
        source=sha(out / "result.json"),
        program=sha(Path(__file__)),
        hands=n,
        candidates=len(g),
        single=int((length == 1).sum()),
        max_score_error=err,
        max_first_draw_error=rate_error,
    )
    (out / "audit.json").write_text(
        json.dumps(report, indent=2, allow_nan=False) + "\n"
    )
    print(report)


if __name__ == "__main__":
    audit(Path(sys.argv[1]))
