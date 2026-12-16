"""Rebuild held hands, check list separation and independently score every predicted distribution."""

from collections import Counter
from pathlib import Path
import math, json, sys
import numpy as np
import torch
from jepa_features import digest, unpack
from jepa_boundaries import schedule
from jepa_worlds import read
from jepa_frontier import check, load
from jepa_hand_fit import restore
from jepa_hand_player import Memory, Prior


def labels(a, meta, z, jobs, models, rates):
    # Each held state is checked directly against the opposing owner's view.
    folder = a / "boundaries"
    cfg = load(a / "hand-data/settings.json")
    sources = dict(
        zip(
            [i for i, j in enumerate(jobs) if j["fold"] != 1],
            cfg["source"],
            strict=True,
        )
    )
    names, copies, h = z["names"], z["copies"], z["hidden"]
    pos = total = probes = 0
    maxerr = 0.0
    exclusions = Counter()
    for i, j in enumerate(jobs):
        if j["fold"] != 2:
            continue
        path = folder / f"{i:04}.json.gz"
        check(digest(path) == sources[i], "changed held trajectory")
        for game, seed in zip(read(path), j["seeds"], strict=True):
            check(game["seed"] == seed and game["pair"] == j["pair"], "deal mismatch")
            if "winner" not in game["end"]:
                continue
            frames = game["turns"]
            if not frames:
                continue
            raw = [bytes.fromhex(x) for f in frames for x in f["x"]]
            d = unpack(raw)
            k, c, n, v = d["kind"], d["cats"], d["nums"], d["card"]
            mem = [Memory(0), Memory(1)]
            checked = [False, False]
            for b, r in enumerate(raw):
                s = b % 2
                f = frames[b // 2]
                check(
                    n[b, 1 + s, 18] == 1 and n[b ^ 1, 2 - s, 18] == 1,
                    "cross-seat label",
                )
                row = dict(x=f["x"][s], base=0, ask="Boundary", actor=s, turn=f["turn"])
                mem[s].observe(row)
                owner = (c[b ^ 1, :, 0] == 2) & (c[b ^ 1, :, 1] == 1) & (k[b ^ 1] == 3)
                cards = Counter(v[b ^ 1, owner].tolist())
                check(
                    sum(cards.values()) == round(float(n[b, 2 - s, 12] * 8)),
                    "hand mismatch",
                )
                visible = (
                    (c[b, :, 0] == 2)
                    & (c[b, :, 1] == 2)
                    & np.isin(k[b], [3, 4])
                    & (v[b] > 0)
                )
                cards.subtract(v[b, visible].tolist())
                size = sum(cards.values())
                pool = {}
                for m in np.flatnonzero(
                    (k[b] == 5) & (c[b, :, 1] == 2) & (n[b, :, 1] == 1)
                ):
                    pool[int(v[b, m])] = round(float(n[b, m, 0] * 4))
                if not 0 < size <= 9 or sum(pool.values()) <= size:
                    exclusions["size" if size else "empty"] += 1
                    continue
                key = meta[pos]
                check(
                    list(key[:5]) == [i, 2, seed, s, f["turn"]], "misordered prediction"
                )
                left, length = map(int, key[5:7])
                take = slice(left, left + length)
                check(
                    dict(zip(names[take].tolist(), copies[take].tolist())) == pool,
                    "wrong public pool",
                )
                check(
                    Counter(dict(zip(names[take].tolist(), h[take].tolist()))) == cards,
                    "wrong target",
                )
                # Exercise the live inference path after a memory has been built.
                if f["turn"] >= 6 and not checked[s]:
                    pred = models.predict(mem[s], row)
                    check(pred["mode"] == "model", "missing audit rates")
                    delta = max(
                        abs(pred["weights"][models.names[card]] - float(w))
                        for card, w in zip(
                            names[take], rates[total : total + length], strict=True
                        )
                    )
                    maxerr = max(maxerr, delta)
                    check(delta < 0.0001, "deployment rates differ")
                    checked[s] = True
                    probes += 1
                total += length
                pos += 1
    check(
        pos == len(meta) == 7318 and total == len(rates) and probes > 200,
        "coverage mismatch",
    )
    return dict(
        hands=pos,
        candidates=total,
        live_checks=probes,
        max_live_error=maxerr,
        excluded=exclusions,
    )


def score(meta, z, pred):
    k = meta[:, 6]
    idx = np.arange(k.sum()) + np.repeat(meta[:, 5] - k.cumsum() + k, k)
    copies = z["copies"][idx].astype(int)
    h = z["hidden"][idx].astype(int)
    g = np.repeat(np.arange(len(k)), k)
    n = np.bincount(g, weights=h).astype(int)
    total = np.bincount(g, weights=copies).astype(int)
    logmulti = np.bincount(
        g, weights=[math.log(math.comb(x, y)) for x, y in zip(copies, h, strict=True)]
    )
    base = logmulti - np.array(
        [math.log(math.comb(m, j)) for m, j in zip(total, n, strict=True)]
    )
    check(np.max(abs(base - pred["uniform"])) < 1e-9, "uniform disagree")
    # Integrate the maximum of the selected clocks using a separate 96-point rule.
    nodes, p = np.polynomial.laguerre.laggauss(96)
    errors = {}
    for arm in ("uniform", "original", "legacy", "snapshot", "history"):
        r = pred[arm + "_weights"].astype(float)
        check(
            (r >= 0.05).all() and (r <= 20).all() and len(r) == len(idx),
            "native bounds",
        )
        remain = np.bincount(g, weights=r * (copies - h))
        at = np.repeat(g, h)
        terms = np.repeat(r, h) / remain[at]
        value = np.zeros(len(meta))
        for point, chance in zip(nodes, p, strict=True):
            value += chance * np.exp(
                np.bincount(at, weights=np.log(-np.expm1(-terms * point)))
            )
        ll = logmulti + np.log(value)
        errors[arm] = float(abs(pred[arm] - ll).max())
        check(errors[arm] < 1e-5, "score disagree")
    return errors


def audit(a):
    torch.set_num_threads(1)
    jobs = schedule(4)
    train, test = [
        {t for j in jobs if j["fold"] == fold for t in j["pair"]} for fold in (0, 2)
    ]
    check(not train & test and (len(train), len(test)) == (48, 24), "list overlap")
    folder = a / "hand-study"
    r = load(folder / "result.json")
    check(
        digest(folder / "scores.npz") == r["evidence"]
        and digest(a / "hand-data/data.npz")
        == load(a / "hand-data/result.json")["data"],
        "changed scores",
    )
    z = dict(np.load(a / "hand-data/data.npz"))
    pred = dict(np.load(folder / "scores.npz"))
    meta = pred["meta"]
    check(np.array_equal(z["meta"][pred["ids"]], meta), "metadata mismatch")
    model = Prior(restore(folder / "history.pt", "history", r["settings"]))
    result = labels(a, meta, z, jobs, model, pred["history_weights"])
    result["max_score_error"] = score(meta, z, pred)
    result.update(
        program=digest(__file__),
        player=digest(Path(__file__).with_name("jepa_hand_player.py")),
        source=digest(folder / "result.json"),
        training_lists=len(train),
        check_lists=len(test),
    )
    for arm, d in r["scores"].items():
        check(abs(pred[arm].mean() - d["mean"]) < 1e-10, "mean mismatch")
    for arm, d in r["differences"].items():
        groups = sorted(set(pred["groups"]))
        delta = pred["history"] - pred[arm]
        draws = np.random.default_rng(260412).integers(
            len(groups), size=(12000, len(groups))
        )
        b = np.array(
            [
                [delta[mask].sum(), mask.sum()]
                for mask in (pred["groups"] == g for g in groups)
            ]
        )
        gain, cnt = b[draws].sum(1).T
        np.testing.assert_allclose(
            [np.mean(delta), *np.percentile(gain / cnt, [2.5, 97.5])],
            [d["mean"], *d["interval95"]],
            rtol=1e-8,
        )
    print(result, flush=True)
    (folder / "audit.json").write_text(json.dumps(result, indent=2) + "\n")


if __name__ == "__main__":
    audit(Path(sys.argv[1]))
