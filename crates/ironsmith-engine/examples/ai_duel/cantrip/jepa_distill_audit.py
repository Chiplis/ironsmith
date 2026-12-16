"""Independent NumPy checks of the distillation fits and the identity review sample."""

import gzip, hashlib, json, random, sys
from pathlib import Path
import numpy as np


def read(path):
    with gzip.open(path) if path.suffix == ".gz" else path.open("rb") as f:
        return json.load(f)


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def require(ok):
    if not ok:
        raise ValueError("different evidence")


def panel(a):
    arrays = {}
    for name in ("swing-study/predictions.npz", "distill/scores.npz"):
        with np.load(a / name, allow_pickle=False) as stored:
            arrays.update(dict(stored))
    return arrays


def refit(a, d):
    root = a / "distill"
    result = read(root / "comparison/settings.json")
    fit = read(root / "fit/settings.json")
    require(
        result["plan"] == fit["plan"] == sha(root / "settings.json")
        and result["scores"] == sha(root / "scores.npz")
        and result["fit"] == sha(root / "fit/settings.json")
    )
    paths = read(a / "long-paths/result.json")["parts"]
    cards = read(a / "swing-vectors/result.json")["files"]
    features = {k: [] for k in ("jepa", "control", "medium")}
    records = {
        k: [] for k in ("ids", "slots", "deal", "seat", "turn", "group", "outcome")
    }
    trace = []
    for i in range(8, 38):
        p = a / f"long-paths/{i:03}.npz"
        q = a / "swing-vectors" / p.name
        require(sha(p) == paths[i]["sha"] and sha(q) == cards[q.name])
        with np.load(p, allow_pickle=False) as b, np.load(q, allow_pickle=False) as z:
            for k in records:
                if k == "outcome":
                    x = b["y"]
                elif k in ("ids", "slots"):
                    x = z[k]
                else:
                    x = b[k]
                records[k].append(x)
            if i < 24:
                step = b["x"][:, :, :5].astype(float)
                trace.append(np.diff(step.mean(axis=(2, 3)), axis=1).ravel())
            for m, v in features.items():
                blocks = []
                for j, scale in enumerate([2, 4, 4]):
                    x = z[m + "_delta"][:, j].astype(float)
                    blocks.append(
                        x
                        / np.maximum(np.linalg.norm(x, axis=1)[:, None], 1e-6)
                        / np.sqrt(scale)
                    )
                v.append(np.column_stack(blocks))
    split = 2838
    data = {k: np.concatenate(v) for k, v in records.items()}
    for k, v in data.items():
        if k != "outcome":
            np.testing.assert_array_equal(v[split:], d[k])
    for k in ("deal", "group"):
        require(not set(data[k][:split]) & set(d[k]))
    y = np.diff(data["outcome"], axis=1).ravel()
    np.testing.assert_array_equal(y[split:], d["y"])
    dense = np.concatenate(trace)
    train = y[:split]
    targets = np.column_stack(
        [
            train,
            (train + dense) / 2,
            # The placebo is randomized within each fitting shard.
            (
                train
                + np.concatenate(
                    [np.random.default_rng(14012).permutation(t) for t in trace]
                )
            )
            / 2,
        ]
    )
    tied = int(np.sum((abs(dense) > 0.032) & (train == 0)))
    require(tied == fit["dense_only"])
    differences = []
    for m, v in features.items():
        x = np.column_stack([np.ones(len(y)), np.concatenate(v)])
        train = x[:split]
        spec = fit["models"][m]
        # Use the normal equations including the unregularized intercept.
        w = np.array(spec["weights"])
        for j, name in enumerate(["terminal", "paired", "placebo"]):
            tag = m + "_" + name
            penalty = spec["penalties"][j]
            require(
                penalty
                == [1000, 100, 10, 1, 0.1][np.argmin(np.array(spec["cv_mse"])[:, j])]
            )
            residual = train.T @ (train @ w[:, j] - targets[:, j])
            residual[1:] += penalty * w[1:, j]
            require(abs(residual).max() < 1e-8)
            score = (x[split:] @ w[:, j]).clip(-1, 1)
            err = float(abs(d[tag] - score).max())
            require(err < 1e-12)
            differences.append(err)
            r = result["methods"][tag]
            require(abs(np.mean((score - d["y"]) ** 2) - r["mse"]) < 1e-12)
            chosen = d["allowed"] & (score > 0.032)
            tie = (d["five"] & d["stop"]) | ((d["five"] != d["stop"]) & (score > 0))
            require(r["direct"]["proposals"] == int(chosen.sum()))
            for kind, accept in [("direct", chosen), ("resolve", tie)]:
                effect = d["y"] * accept
                require(
                    sum(effect > 0) == r[kind]["rescues"]
                    and sum(effect < 0) == r[kind]["harms"]
                    and sum(effect) == r[kind]["net"]
                )
    _, idx = np.unique(d["group"], return_inverse=True)
    delta = (d["medium_paired"] - d["y"]) ** 2 - (d["medium_terminal"] - d["y"]) ** 2
    n = np.bincount(idx)
    samples = np.random.default_rng(84124).integers(len(n), size=(12000, len(n)))
    bootstrap = np.bincount(idx, weights=delta)[samples].sum(1) / n[samples].sum(1)
    intervals = np.quantile(bootstrap, [0.025, 0.975])
    np.testing.assert_allclose(intervals, result["primary"]["interval95"], atol=1e-12)
    require(abs(delta.mean() - result["primary"]["delta"]) < 1e-12)
    return dict(
        menus=len(y),
        heads=len(differences),
        dense_only=tied,
        score_tolerance=1e-12,
        positive_medium=int((d["medium_paired"] > 0).sum()),
        max_medium=float(np.max(d["medium_paired"])),
        primary=result["primary"],
    )


def vote(gaps):
    return len(gaps) == 2 and min(gaps) >= -0.01 and sum(gaps) >= 0.064


def recount(a, d):
    folder = a / "identity-panel"
    report = read(folder / "result.json")
    votes = read(folder / "votes/settings.json")
    require(
        report["plan"] == votes["plan"] == sha(folder / "settings.json")
        and report["votes"] == sha(folder / "votes/settings.json")
    )
    schedule = read(a / "resample-panel/deals/settings.json")["cases"]
    answers = {r["id"]: r for r in votes["rows"]}
    rows = read(a / "symmetric/votes/settings.json")["rows"]
    names = np.load(a / "breadth/moves.npz", allow_pickle=False)
    y = d["y"]
    np.testing.assert_array_equal(names["deal"][-len(y) :], d["deal"])
    np.testing.assert_array_equal(np.diff(names["y"][-len(y) :], axis=1).ravel(), y)
    families = names["family"][-len(y) :]
    granted = {arm: np.zeros_like(y) for arm in ("history", "uniform", "identity")}
    for r in rows:
        if r["eligible"]:
            require(vote(r["gaps"]) == r["accept"]["symmetric"])
            granted[r["arm"]][r["id"]] = vote(r["gaps"])
    weights = read(a / "path-fit-38/weights/settings.json")["models"]["static-5"][
        "weights"
    ]
    seen = set()
    for j, case in enumerate(schedule):
        p = folder / f"{j:03}.json.gz"
        require(sha(p) == votes["files"][p.name])
        saved = read(p)
        require(saved["plan"] == votes["plan"])
        expected = {q["id"]: q for q in case["queries"] if q["broad"]}
        for entry in saved["identity"]["items"]:
            i = entry["id"]
            ref = expected.pop(i)
            r = entry["record"]
            require(
                i not in seen
                and r["observation"] == d["ids"][i] == ref["obs"]
                and ref["choices"] == r["choices"]
                and d["deal"][i] == case["seed"]
                and y[i] != 0
            )
            seen.add(i)
            rng = random.Random("turn-v1:" + ref["obs"])
            gaps = []
            for trial in r["samples"]:
                require(
                    rng.getrandbits(56) == trial["salt"]
                    and len(gaps) < 2
                    and (not gaps or gaps[0] >= -0.01)
                )
                if "error" in trial:
                    continue
                t = trial["traces"]["static-5"]
                x = np.diff(np.array(t["x"]), axis=0)[0]
                if len(x) < 5:
                    k = min(len(x) - 1, 2)
                    gap = (
                        x[k, 0]
                        if np.any(np.array(t["end"])[:, k])
                        else (x[k, 0] + x[0, 0]) / 2
                    )
                else:
                    w = np.exp(weights)
                    if np.any(np.array(t["end"])[:, -1]):
                        w[:-1] = 0
                    gap = (x * w).sum() / w.sum()
                gaps.append(float(gap))
            np.testing.assert_allclose(gaps, answers[i]["gaps"], atol=1e-10, rtol=0)
            require(
                vote(gaps) == answers[i]["change"] == (r["choice"] == r["choices"][1])
            )
            granted["identity"][i] = vote(gaps)
        require(not expected)
    require(len(seen) == 200 and len(schedule) == 123 and set(answers) == seen)
    for key in ("history", "identity"):
        effects = y * granted[key]
        r = report[key]
        require(
            [int(sum(effects * m > 0)) for m in [1, -1]] == [r["rescues"], r["harms"]]
        )
        require(
            [len(np.unique(d["deal"][effects * m > 0])) for m in [1, -1]]
            == [r["rescued_deals"], r["harmed_deals"]]
        )
    delta = y * (granted["identity"] - granted["history"])
    for name, seed in [("group", 9713), ("deal", 9714)]:
        keys, idx = np.unique(d[name], return_inverse=True)
        res = np.random.default_rng(seed).integers(0, len(keys), (10000, len(keys)))
        counts = np.bincount(idx, weights=delta)[res].sum(1)
        interval = np.quantile(counts, [0.025, 0.975]).tolist()
        require(
            interval
            == report["difference"]["matchup95" if name == "group" else "deal95"]
        )
    require(report["difference"]["net"] == delta.sum())
    breakdown = {}
    for k in ("identity", "history", "uniform"):
        effects = y * granted[k]
        breakdown[k] = {
            family: [
                int(sum((effects * sign > 0) & (families == family)))
                for sign in [1, -1]
            ]
            for family in ("pass/activate", "land/land")
        }
    return dict(
        menus=len(y),
        decisions=len(seen),
        deals=len(schedule),
        contrast=report["difference"],
        exploratory_rescues_and_harms=breakdown,
    )


if __name__ == "__main__":
    a = Path(sys.argv[1])
    d = panel(a)
    print(json.dumps(dict(distill=refit(a, d), identity=recount(a, d)), indent=2))
