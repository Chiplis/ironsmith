"""Rebuild breadth budgets and bootstrap the comparison to the five-turn control."""

from pathlib import Path
import numpy as np
import sys, json
from jepa_frontier import digest, load, check
from jepa_extension_random import bootstrap
from jepa_long_paths import SPLIT, LIMIT


def decisions(x, t, p):
    v = x[:, :, 0].astype(float)
    dv = v[:, 1] - v[:, 0]
    if p["rule"] == "guide":
        q = dv[:, 0]
    else:
        a, b = v.mean(2).T
        z = np.column_stack(
            (
                np.ones(len(v)),
                np.arcsinh(40 * dv),
                abs(np.arcsinh(40 * dv)),
                np.tanh(100 * dv),
                np.log1p(50 * np.ptp(dv, axis=1)),
                np.max(abs(dv), axis=1) <= 1e-6,
                a,
                abs(2 * a - 1),
                np.ptp(v[:, 0], axis=1),
                np.ptp(v[:, 1], axis=1),
                dv.min(1) > 0,
                dv.max(1) < 0,
                1 - abs(2 * a - 1),
                1 - abs(2 * b - 1),
                abs(a - b),
                np.arcsinh(40 * (b - a)),
                abs(np.arcsinh(40 * (b - a))),
                np.ptp(v, axis=2).mean(1),
                abs(1 - a - b),
            )
        )
        q = 1 / (
            (1 + np.exp(-(z @ p["w"]).clip(-50, 50))) * (z @ p["cost"]).clip(0.25, 2)
        )
    return t[:, :, 0].any(1) | ((np.max(abs(dv), axis=1) > 1e-6) & (q >= p["cutoff"]))


def run(root):
    folder = root / "triage"
    spec = load(folder / "settings.json")
    info = load(folder / "result.json")
    for field, file in [
        ("plan", "settings.json"),
        ("weights", "weights/settings.json"),
        ("predictions", "predictions.npz"),
        ("data", "../breadth/result.json"),
    ]:
        check(info[field] == digest(folder / file), "changed experiment")
    for name, h in spec["code"].items():
        check(digest(Path(__file__).with_name(name)) == h, "wrong code " + name)
    weights = load(folder / "weights/settings.json")
    check(weights["settings"] == info["plan"], "different registration")
    src = load(root / "long-paths/result.json")
    check(spec["source"] == digest(root / "long-paths/result.json"), "changed archive")
    pieces = []
    for i in range(SPLIT, LIMIT):
        f = root / "long-paths" / f"{i:03}.npz"
        check(digest(f) == src["parts"][i]["sha"], "changed trajectory")
        with np.load(f, allow_pickle=False) as part:
            pieces.append(dict(part))
    d = {key: np.concatenate([x[key] for x in pieces]) for key in pieces[0]}
    with np.load(folder / "predictions.npz", allow_pickle=False) as pred:
        r = dict(pred)
    meta = load(root / "breadth/result.json")
    f = root / "breadth/moves.npz"
    check(meta["data"] == digest(f), "wrong actions")
    with np.load(f, allow_pickle=False) as f:
        data = {k: f[k][meta["train"] :] for k in f.files}
    for k in ("deal", "seat", "turn", "group"):
        check(
            np.array_equal(d[k], r[k])
            and (k == "group" or np.array_equal(d[k], data[k])),
            "incorrect alignment",
        )
    y = d["y"][:, 1] - d["y"][:, 0]
    check(
        np.array_equal(y, r["y"]) and np.array_equal(data["y"], d["y"]),
        "different outcomes",
    )
    with np.load(root / "extension/scores.npz", allow_pickle=False) as old:
        check(np.array_equal(old["horizon"], r["horizon"]), "different routing")
        uncapped = old["selective"]
    g = d["group"]
    x, t = d["x"], d["end"]
    included = data["admitted"]
    regular = data["kind"] == "resources"
    more = data["kind"] != "other"
    h = r["horizon"]
    base = regular & (r["five"] >= spec["margin"])
    tables = {}
    for name, row in info["methods"].items():
        mask = (
            regular
            if name.endswith("-main")
            else more if name.endswith("-plus") else included
        )
        fixed = name.startswith("fixed")
        go = mask
        if name in weights["rules"]:
            go = decisions(x, t, weights["rules"][name]) & mask
            check(np.array_equal(go, r[name + "_extend"]), "route mismatch")
        depth = np.where(mask, np.where(go, 5 if fixed else h, 1), 0)
        used = np.arange(9)[None, None, :] < depth[:, None, None]
        alive = np.concatenate((np.ones_like(t[:, :, :1]), ~t[:, :, :8]), axis=2)
        price = np.stack(
            ((used & alive).sum((1, 2)), (used * d["cost"]).sum((1, 2))), axis=1
        )
        chosen = go & (r["five" if fixed else "selective"] >= spec["margin"])
        check(
            np.array_equal(price, r[name + "_cost"])
            and np.array_equal(price.sum(0), [row["turns"], row["prompts"]]),
            "work mismatch",
        )
        check(
            np.array_equal(chosen, r[name + "_kept"])
            and y[chosen].sum() == row["net"]
            and (y[chosen] == 1).sum() == row["rescues"]
            and (y[chosen] == -1).sum() == row["harms"],
            "proposal mismatch",
        )
        diff = y * (chosen.astype(float) - base)
        tables[name] = dict(
            vs_five=int(diff.sum()),
            interval=bootstrap(g, diff),
            gains=int((diff > 0).sum()),
            losses=int((diff < 0).sum()),
            gain_deals=int(len(np.unique(d["deal"][diff > 0]))),
            loss_deals=int(len(np.unique(d["deal"][diff < 0]))),
        )
        if not fixed:
            tables[name]["uncapped_net"] = int(
                y[go & (uncapped >= spec["margin"])].sum()
            )
        print(name, tables[name], flush=True)
    output = dict(
        source=digest(folder / "result.json"),
        program=digest(Path(__file__)),
        comparisons=tables,
    )
    (folder / "audit.json").write_text(json.dumps(output, indent=2) + "\n")


if __name__ == "__main__":
    run(Path(sys.argv[1]))
