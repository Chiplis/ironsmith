"""Reconstruct the direction study from the original legal menus, outcomes and model files."""

from pathlib import Path
import gzip, hashlib, json, sys
import numpy as np
from sklearn.linear_model import LogisticRegression
import torch
from jepa_card_player import CardPlayer
from jepa_frontier import check


def sha(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()


def read(p):
    if p.suffix == ".gz":
        with gzip.open(p) as f:
            return json.load(f)
    return json.loads(p.read_text())


def rebuild(a):
    src = a / "swing-vectors"
    plan = read(src / "settings.json")
    res = read(src / "result.json")
    check(sha(src / "settings.json") == res["plan"], "wrong vector plan")
    players = {}
    cfg = {}
    for key, row in plan["models"].items():
        model = a / row["name"] / "model.pt"
        cfg[key] = read(model.with_name("settings.json"))
        check(
            sha(model) == row["checkpoint"]
            and cfg[key]["shards"] == plan["inputs"][:8],
            "changed teacher data",
        )
        players[key] = CardPlayer(None, model)
    check(
        dict(cfg["jepa"], weight=0) == cfg["control"] and cfg["jepa"]["weight"] == 1,
        "unmatched losses",
    )
    groups = [set(), set(), set()]
    old = {}
    arrays = []
    max_gap = 0
    checked = 0
    for j in range(38):
        path = a / "card-data-0" / f"{j:03}.npz"
        check(sha(path) == plan["inputs"][j], "shard mismatch")
        with np.load(path, allow_pickle=False) as data:
            hashes = json.loads(str(data["meta"]))["hashes"]
        rows = {}
        for k, h in zip(range(8 * j, 8 * j + 8), hashes, strict=True):
            original = a / "card-games-0" / f"{k:04}.json.gz"
            check(sha(original) == h, "changed data")
            for game in read(original):
                g = tuple(sorted(game["pair"]))
                groups[0 if j < 8 else 1 if j < 24 else 2].add(g)
                if j < 8:
                    continue
                for b in game["branches"]:
                    if "winner" not in b["end"]:
                        continue
                    i = (game["seed"], b["turn"], b["seat"])
                    check(i not in rows, "duplicate key")
                    row = [r for r in game["rows"] if r["turn"] == b["turn"]][
                        b["index"]
                    ]
                    check(
                        row == b["rows"][0]
                        and "truth" not in row
                        and row["actor"] == i[2]
                        and row["base"] == b["base"],
                        "invalid menu",
                    )
                    result = [
                        0.5 if t["winner"] is None else float(t["winner"] == i[2])
                        for t in [game["end"], b["end"]]
                    ]
                    rows[i] = (g, row, [b["base"], b["other"]], result)
        if j < 8:
            continue
        path = src / f"{j:03}.npz"
        check(sha(path) == res["files"][path.name], "vector integrity")
        with np.load(path, allow_pickle=False) as file:
            z = {n: file[n] for n in file if n != "plan"}
        with np.load(a / "long-paths" / path.name, allow_pickle=False) as d:
            z.update({n: d[n] for n in ("turn", "seat", "deal", "group")})
            labels = d["y"]
        check(len(rows) == len(z["ids"]), "coverage")
        for i, signature in enumerate(z["ids"]):
            key = tuple(int(z[n][i]) for n in ("deal", "turn", "seat"))
            g, row, choices, y = rows.pop(key)
            check(
                old.setdefault(g, int(z["group"][i])) == z["group"][i],
                "mismatched groups",
            )
            raw = bytes.fromhex(row["x"])
            check(
                hashlib.sha256(raw).hexdigest() == signature
                and list(z["slots"][i]) == [key[2], *[x + raw[3] for x in choices]]
                and list(labels[i]) == y,
                "mismatched intervention",
            )
            if i == 0:
                for name, net in players.items():
                    p0, p1 = net.actions(row, choices)
                    gap = abs((p1 - p0) - float(z[name + "_q"][i].mean()))
                    check(gap < 2e-5, "live action gap")
                    checked += 1
                    max_gap = max(max_gap, gap)
        z["y"] = labels[:, 1] - labels[:, 0]
        arrays.append(z)
    check(
        list(map(len, groups)) == [64, 128, 112]
        and len(set.union(*groups)) == 304
        and len(set(old.values())) == len(old),
        "overlapping matchups",
    )

    def combine(items):
        return {k: np.concatenate([r[k] for r in items]) for k in items[0]}

    return (
        combine(arrays[:16]),
        combine(arrays[16:]),
        dict(
            menus=sum(len(r["ids"]) for r in arrays),
            matchups=list(map(len, groups)),
            live_forecasts=checked,
            maximum_gap=max_gap,
        ),
    )


def x(d, model, kind):
    if kind == "score":
        return np.tanh(20 * d[model + "_q"].astype(float)) / np.sqrt(2)
    fields = [0] if kind == "action" else [1, 2]
    result = []
    for n in fields:
        raw = d[model + "_delta"][:, n, :].astype(float)
        result.append(raw / np.sqrt(np.maximum((raw**2).sum(1, keepdims=True), 1e-12)))
    return np.hstack(result) / np.sqrt(len(fields))


def audit(a):
    torch.set_num_threads(1)
    dest = a / "swing-study"
    result = read(dest / "result.json")
    cfg = read(dest / "settings.json")
    for label, fn in [
        ("heads", "heads/settings.json"),
        ("predictions", "predictions.npz"),
        ("plan", "settings.json"),
    ]:
        check(result[label] == sha(dest / fn), "report mismatch")
    check(result["inputs"] == sha(a / "swing-vectors/result.json"), "unknown source")
    train, test, report = rebuild(a)
    heads = read(dest / "heads/settings.json")["models"]
    with np.load(dest / "predictions.npz", allow_pickle=False) as data:
        pred = dict(data)
    for k in ("deal", "turn", "seat", "slots", "ids", "group", "y"):
        np.testing.assert_array_equal(test[k], pred[k])
    with np.load(a / "breadth/moves.npz", allow_pickle=False) as broad:
        np.testing.assert_array_equal(broad["admitted"][4215:], pred["allowed"])
    y = test["y"]
    m = y != 0
    used = train["y"] != 0
    target = (train["y"][used] > 0).astype(int)
    max_err = 0
    max_grad = 0
    for name, model in heads.items():
        which, kind = name.split("_")
        z = x(train, which, kind)[used]
        t = x(test, which, kind)
        w = np.array(model["weights"])
        lam = model["penalty"]
        check(lam == cfg["penalties"][np.argmin(model["cv"])], "wrong penalty")
        fitted = LogisticRegression(
            C=1 / lam, tol=1e-11, max_iter=1000, solver="lbfgs"
        ).fit(z, target)
        max_err = max(
            max_err, float(np.abs(fitted.decision_function(t) - pred[name]).max())
        )
        v = 1 / (1 + np.exp(-w[0] - z @ w[1:])) - target
        max_grad = max(
            max_grad, abs(float(v.sum())), float(np.abs(z.T @ v + lam * w[1:]).max())
        )
        np.testing.assert_allclose(w[0] + t @ w[1:], pred[name], atol=1e-10)
        f, s = pred["five"], pred["stop"]
        yes = pred[name] > 0
        r = result["methods"][name]
        for key, mask in [
            ("resolve", (f & s) | (yes & (f ^ s))),
            ("veto", (f | s) & yes),
            ("direct", yes),
        ]:
            take = mask & pred["allowed"]
            check(
                r[key]["net"] == y[take].sum()
                and r[key]["rescues"] == (y[take] > 0).sum()
                and r[key]["harms"] == (y[take] < 0).sum(),
                "wrong decision rate",
            )
            if key == "direct":
                check(r[key]["proposals"] == take.sum(), "coverage")
    check(
        max_grad < 1.01e-6 and max_err < 1e-4 and len(heads) == 9, "independent refit"
    )
    loss = lambda name: np.log1p(np.exp(-y[m] * pred[name][m]))
    delta = loss("jepa_future") - loss("control_future")
    pairs = np.unique(test["group"])
    ids = test["group"][m]
    sums = np.array([sum(delta[ids == g]) for g in pairs])
    sizes = np.array([sum(ids == g) for g in pairs])
    take = np.random.default_rng(cfg["bootstrap"]).choice(
        len(pairs), (12000, len(pairs))
    )
    bounds = np.percentile(sums[take].sum(1) / sizes[take].sum(1), [2.5, 97.5])
    check(len(pairs) == 110 and np.count_nonzero(m) == 201, "invalid held set")
    np.testing.assert_allclose(bounds, result["primary"]["interval95"], atol=1e-10)
    np.testing.assert_allclose(delta.mean(), result["primary"]["delta"], atol=1e-10)
    report.update(
        program=sha(Path(__file__)),
        source=sha(dest / "result.json"),
        heads=len(heads),
        maximum_refit_error=max_err,
        maximum_gradient=max_grad,
        interval95=bounds.tolist(),
        delta=float(delta.mean()),
    )
    tmp = dest / "audit.tmp"
    tmp.write_text(json.dumps(report, indent=2) + "\n")
    tmp.replace(dest / "audit.json")
    print(report)


if __name__ == "__main__":
    audit(Path(sys.argv[1]))
