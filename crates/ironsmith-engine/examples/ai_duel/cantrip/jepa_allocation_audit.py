"""Check exported tree predictions, routing, marginal costs and clustered effects."""

from pathlib import Path
import sys, json
import numpy as np
from jepa_frontier import load, digest, check
from jepa_allocation import observation
from jepa_triage import design
from jepa_extension_random import bootstrap


def walk(z, model):
    starts, feat, cut, low, high, out = (
        model[k] for k in ("start", "feature", "cut", "left", "right", "leaf")
    )
    check(
        len(starts) == 128 and starts[0] == 0 and np.all(np.diff(starts) > 0),
        "wrong tree count",
    )
    z = np.asarray(z, np.float32)
    values = np.zeros((len(z), 4))
    for root, limit in zip(starts, [*starts[1:], len(feat)], strict=True):
        i = np.full(len(z), root)
        for j in range(11):
            live = np.where(feat[i] >= 0)[0]
            if not len(live):
                break
            p = i[live]
            check(np.all(feat[p] < z.shape[1]), "invalid feature")
            i[live] = np.where(z[live, feat[p]] > cut[p], high[p], low[p])
            check(np.all((i >= root) & (i < limit)), "crossed tree")
        check((feat[i] < 0).all(), "missing leaf")
        values += out[i] / 128
    return values


def compare_menus(a, ctx):
    """Check all action features against original prompts, in archive order."""
    texts = load(Path("texts.json"))
    vocab = [""] + [texts.get(n, "") for n in load(Path("names.json"))]
    count = 0
    for part in range(24, 38):
        r = load(a / f"recurrence/{part:03}.json.gz")["rows"]
        # The collector samples at most one alternative per teacher turn.
        for job in range(part * 8, part * 8 + 8):
            games = load(a / f"card-games-0/{job:04}.json.gz")
            refs = {g["seed"]: g for g in games}
            for e in r:
                if e["job"] != job:
                    continue
                row = refs[e["seed"]]["rows"][e["index"]]
                data = observation(row, [row["base"], e["other"]], vocab)
                check(
                    row["actor"] == e["seat"]
                    and row["turn"] == e["turn"]
                    and np.array_equal(data[0], ctx[count]),
                    "inconsistent live input",
                )
                count += 1
    check(count == len(ctx), "missing menu")
    return count


def run(a):
    folder = a / "allocation"
    cfg = load(folder / "settings.json")
    score = load(folder / "result.json")
    policies = load(folder / "weights/settings.json")
    check(
        score["plan"] == policies["plan"] == digest(folder / "settings.json")
        and score["weights"] == digest(folder / "weights/settings.json")
        and score["predictions"] == digest(folder / "predictions.npz"),
        "model drift",
    )
    for k, h in cfg["inputs"].items():
        check(digest(a / k) == h, "changed data")
    for k, h in cfg["source"].items():
        check(digest(a / "v76" / k) == h, "changed source")
    with np.load(folder / "predictions.npz", allow_pickle=False) as z:
        pred = dict(z)
    with np.load(a / "triage/predictions.npz", allow_pickle=False) as z:
        base = dict(z)
    ref = base["switch_kept"]
    y = base["y"]
    check(
        np.array_equal(pred["y"], y)
        and np.array_equal(pred["group"], base["group"])
        and np.array_equal(pred["deal"], base["deal"])
        and np.array_equal(pred["gap"], base["selective"]),
        "wrong reference",
    )
    check(
        np.array_equal(pred["ref"], base["fixed-main_cost"])
        and np.array_equal(pred["ref"].sum(0), score["budget"]),
        "wrong budget",
    )
    x, t, ctx, ok = [pred[k] for k in ("x", "t", "context", "allowed")]
    check(x.shape == (2388, 2, 1, 3) and t.shape == (2388, 2, 1), "unexpected preview")
    menus = compare_menus(a, ctx)
    z = design(x, t)
    distinct = np.max(np.abs(x[:, 1] - x[:, 0]), axis=(1, 2)) > 1e-6
    required = t.any((1, 2))
    summaries = {}
    for name, rule in policies["rules"].items():
        tree = folder / (name + ".npz")
        check(rule["sha"] == digest(tree), "different forest")
        with np.load(tree, allow_pickle=False) as f:
            vote, net, gap, cost = walk(
                z if name == "bare" else np.column_stack([z, ctx]), dict(f)
            ).T
        benefit = vote if name == "imitation" else (net + gap) / 2
        q = benefit / np.maximum(0.25, np.minimum(2.0, cost))
        extend = ok & (required | (distinct & (q >= rule["cutoff"])))
        pick = extend & (pred["gap"] >= 0.032)
        check(
            np.allclose(pred[name + "_rank"], q, rtol=0, atol=1e-12)
            and np.array_equal(pred[name + "_extend"], extend)
            and np.array_equal(pred[name + "_selected"], pick),
            "vote mismatch",
        )
        used = pred["preview"][ok].sum(0) + (pred["deep"] - pred["preview"])[
            extend
        ].sum(0)
        actual = score["stats"][name]
        delta = y * (pick * 1.0 - ref)
        check(
            np.array_equal(used, actual["work"])
            and bool((used <= score["budget"]).all()) == actual["within"]
            and int(y[pick].sum()) == actual["net"]
            and int((y[pick] > 0).sum()) == actual["rescues"]
            and int((y[pick] < 0).sum()) == actual["harms"],
            "evidence mismatch",
        )
        check(
            actual["interval95"] == bootstrap(base["group"], delta)
            and actual["difference"] == delta.sum()
            and actual["requests"] == int((extend & (pred["gap"] >= 0.016)).sum()),
            "wrong effects",
        )
        summaries[name] = dict(
            changed=int((pick != ref).sum()),
            positive=int((delta > 0).sum()),
            negative=int((delta < 0).sum()),
            net=int(delta.sum()),
            work=used.tolist(),
        )
    result = dict(
        source=digest(folder / "result.json"),
        program=digest(Path(__file__)),
        menus=menus,
        trees=128 * len(summaries),
        summary=summaries,
    )
    (folder / "audit.json").write_text(json.dumps(result, indent=2) + "\n")
    print(result)


if __name__ == "__main__":
    run(Path(sys.argv[1]))
