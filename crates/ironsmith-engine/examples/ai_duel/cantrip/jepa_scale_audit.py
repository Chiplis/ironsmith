"""Verify a locked paired transformer evaluation from the exported forecasts only."""

from pathlib import Path
import sys, json, time, hashlib
import numpy as np

NAMES = ("action", "leaf_1", "leaf_3")


def digest(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()


def load(p):
    return json.loads(p.read_bytes())


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def config(a):
    plan = load(a / "scale-38x25/settings.json")
    j, c = plan["models"]["jepa"], plan["models"]["control"]
    require(
        dict(j, weight=0) == c
        and j["weight"] == 1
        and j["parameters"] == 5259604
        and j["epochs"] == 1
        and len(j["shards"]) == 63
        and plan["first"] == 38
        and plan["stop"] == 49
        and plan["bootstrap"] == 10000
        and plan["seed"] == 59921
        and plan["margin"] == 0.032,
        "mismatched training plan",
    )
    for k, h in plan["source"].items():
        require(digest(a / "v50" / k) == h, "revised program " + k)
    checks = {}
    for name, folder in plan["names"].items():
        path = a / folder
        report = load(path / "result.json")
        history = report["history"]
        require(
            len(history) == 1
            and (history[0]["epoch"], history[0]["seen"], history[0]["step"])
            == (1, 1184579, 9261)
            and load(path / "settings.json") == plan["models"][name]
            and digest(path / "model.pt") == report["sha256"],
            "wrong checkpoint",
        )
        checks[name] = report["sha256"]
    require(
        len(set(checks.values())) == 2
        and len(plan["jobs"]) == 88
        and len({tuple(sorted(k["pair"])) for k in plan["jobs"]}) == 88,
        "invalid control or schedule",
    )
    keys = {}
    for i, k in enumerate(plan["jobs"]):
        for s in k["seeds"]:
            require(s not in keys, "repeated deal")
            keys[s] = i
    require(len(keys) == 352, "changed schedule")
    return plan, checks, keys


def review(arr, keys, stats, margin=0.032, seed=59921, draws=10000):
    require(
        arr.ndim == 2 and arr.shape[1] == 5 and len(arr) and np.isfinite(arr).all(),
        "bad matrix",
    )
    match, deal, y, j, c = arr.astype(float).T
    require(
        np.array_equal(deal.astype(int), deal)
        and np.isin(y, [-1, -0.5, 0, 0.5, 1]).all()
        and np.max(np.abs([j, c])) <= 1
        and all(keys.get(int(s)) == i for s, i in zip(deal, match, strict=True)),
        "wrong pair or target",
    )
    groups = np.unique(match)
    require(
        (
            len(arr),
            len(groups),
            len(np.unique(deal)),
            int((y > 0).sum()),
            int((y < 0).sum()),
        )
        == tuple(stats[k] for k in ("rows", "matchups", "deals", "rescues", "harms")),
        "sample mismatch",
    )
    for k, p in (("jepa", j), ("control", c)):
        take = p >= margin
        win = take & (y > 0)
        m = stats[k]
        check = dict(
            rescued_ranked=np.sum((y > 0) & (p > 0)),
            harms_ranked=np.sum((y < 0) & (p < 0)),
            selected=np.sum(take),
            rescues=win.sum(),
            harms=np.sum(take & (y < 0)),
            net=y @ take.astype(float),
            distinct_rescue_deals=len(np.unique(deal[win])),
        )
        require(
            all(m[key] == v for key, v in check.items())
            and abs(m["mse"] - (y - p) @ (y - p) / len(y)) <= 1e-12,
            "policy metric",
        )
    pairs = np.array([match == key for key in groups], float)
    indices = np.random.default_rng(seed).choice(len(groups), size=(draws, len(groups)))
    sizes = pairs.sum(1)[indices].sum(1)
    failed = (j >= margin) != (c >= margin)
    improvement = np.where(j >= margin, y, 0) - np.where(c >= margin, y, 0)
    for name, diff in (
        ("mse", (j - c) * (j + c - 2 * y)),
        ("net_per_pair", improvement),
    ):
        grouped = pairs @ diff
        interval = np.percentile(grouped[indices].sum(1) / sizes, [2.5, 97.5])
        report = stats[name]
        require(
            abs(report["difference"] - grouped.sum() / len(y)) < 1e-12
            and np.allclose(interval, report["interval95"], atol=1e-12, rtol=0),
            "wrong paired result",
        )
    return dict(
        rows=len(y),
        matchups=len(groups),
        different=int(failed.sum()),
        helped=int((improvement > 0).sum()),
        hurt=int((improvement < 0).sum()),
        neutral_changes=int((failed & (improvement == 0)).sum()),
        net=float(improvement.sum()),
    )


def run(a, wait):
    out = a / "scale-38x25"
    plan, checks, keys = config(a)
    if wait:
        while not (out / "result.json").exists():
            time.sleep(20)
    result = load(out / "result.json")
    require(
        result["schedule"] == digest(out / "settings.json")
        and checks == result["models"]
        and len(set(result["shards"])) == 11
        and not set(result["shards"]) & set(plan["models"]["jepa"]["shards"])
        and result["columns"] == ["matchup", "deal", "outcome", "jepa", "control"]
        and result["predictions"] == digest(out / "predictions.npz"),
        "inconsistent exports",
    )
    with np.load(out / "predictions.npz", allow_pickle=False) as z:
        require(set(z) == set(NAMES) == set(result["results"]), "missing endpoint")
        data = {k: review(z[k], keys, result["results"][k]) for k in NAMES}
    rec = dict(
        program=digest(Path(__file__)), source=digest(out / "result.json"), summary=data
    )
    (out / "audit.tmp").write_text(json.dumps(rec, indent=2) + "\n")
    (out / "audit.tmp").replace(out / "audit.json")
    print(data)


if __name__ == "__main__":
    run(Path(sys.argv[1]), "--follow" in sys.argv)
