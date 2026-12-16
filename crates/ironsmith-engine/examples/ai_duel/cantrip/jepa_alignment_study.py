"""Does predicted change in latent space help decide which sampled menus to extend?"""

from pathlib import Path
import sys, json, time
import numpy as np
from jepa_frontier import check, load
from jepa_features import digest
from jepa_worlds import manifest
from jepa_alignment import START, SPLIT, LIMIT
from jepa_extension import MARGIN, BUDGET, work, horizon
from jepa_extension_fit import collect
from jepa_extension_audit import estimates
from jepa_extension_random import bootstrap
from jepa_triage import design, calibrate
from jepa_reversal import logistic, sigmoid

RULES = ("plain", "scores", "magnitude", "aligned")


def register(a):
    base = a / "alignment"
    cfg = load(base / "settings.json")
    check(
        cfg["source"] == digest(a / "long-paths/result.json")
        and cfg["code"]["jepa_alignment.py"]
        == digest(Path(__file__).with_name("jepa_alignment.py")),
        "changed paired predictions",
    )
    t = load(a / "triage/settings.json")
    check(
        t["models"]
        == [
            digest(a / p)
            for p in (
                "extension/weights/settings.json",
                "path-fit-38/weights/settings.json",
            )
        ]
        and load(a / "breadth/result.json")["data"] == digest(a / "breadth/moves.npz"),
        "changed forecasts",
    )
    out = a / "alignment-study"
    manifest(
        out,
        dict(
            inputs=digest(base / "settings.json"),
            models=t["models"],
            reference=digest(a / "triage/result.json"),
            menus=digest(a / "breadth/moves.npz"),
            sources={
                k: digest(Path(__file__).with_name(k))
                for k in (
                    "jepa_alignment.py",
                    "jepa_alignment_study.py",
                    "jepa_triage.py",
                    "jepa_reversal.py",
                    "jepa_extension_fit.py",
                    "jepa_extension_audit.py",
                    "jepa_extension_random.py",
                )
            },
            rules=list(RULES),
            primary="Net rescues of aligned minus magnitude. Same transformer, value and policy heads, measured embedding shifts, and costs. Only aligned can compare predicted and simulated directions. Require charges no higher than fixed five on the short list for both turns and prompts.",
            secondary="One-turn scores alone, scalar card predictions, conditional log loss, and paired alignment versus another decision from the same action family. Include full prior v66 rule as a historical comparison only. Matchup bootstrap with all groups.",
            fit="Encoder frozen on shards 0-7. Fit logistic switch predictor on 8-23 with group id divisible by four reserved for budget only. Check on 24-37, which has been used before. The underlying frozen depth teacher used the first 24 shards. No validation or confirmation games.",
            budget=BUDGET,
            cap=160,
            margin=MARGIN,
        ),
    )
    return out


def read(a, start, end):
    check(START <= start < end <= LIMIT, "out of panel")
    root = a / "alignment"
    r = load(root / "result.json")
    check(
        r["plan"] == digest(root / "settings.json")
        and len(r["parts"]) == LIMIT - START,
        "missing shards",
    )
    rows = []
    for i in range(start, end):
        file = root / f"{i:03}.npz"
        record = r["parts"][i - START]
        check(
            record["shard"] == i and record["sha"] == digest(file),
            "changed representation",
        )
        with np.load(file, allow_pickle=False) as f:
            rows.append(dict(f))
    x = {k: np.concatenate([r[k] for r in rows]) for k in rows[0]}
    source = load(a / "long-paths/result.json")
    d = collect(a, source, range(start, end))
    offset = sum(p["count"] for p in source["parts"][:start])
    with np.load(a / "breadth/moves.npz", allow_pickle=False) as pack:
        s = slice(offset, offset + len(d["turn"]))
        for k in ("turn", "seat", "deal"):
            check(
                np.array_equal(pack[k][s], x[k]) and np.array_equal(d[k], x[k]),
                "misaligned trajectory",
            )
        x["family"] = pack["family"][s]
        x["allowed"] = pack["admitted"][s]
        x["main"] = pack["kind"][s] == "resources"
    check(
        np.array_equal(x["live"], ~d["end"][:, :, 0].any(1))
        and np.all(x["main"] <= x["allowed"]),
        "bad boundaries",
    )
    model = load(a / "extension/weights/settings.json")["model"]
    reference = load(a / "path-fit-38/weights/settings.json")["models"]["static-5"]
    x["gap"] = estimates(d, model, reference, 160)[0]
    x["depth"] = horizon(d["x"], d["end"], model)
    x["plain"] = design(d["x"][:, :, :1], d["end"][:, :, :1])
    for key, h in (("deep", x["depth"]), ("cheap", 1), ("five", 5)):
        x[key] = work(d["end"], d["cost"], h)[:, :2]
    x["five"] *= x["main"][:, None]
    x["forced"] = ~x["live"] & x["allowed"]
    x["need"] = x["allowed"] & x["live"] & (x["depth"] > 1)
    x["group"] = d["group"]
    x["gain"] = d["y"][:, 1] - d["y"][:, 0]
    return x


def unit(v):
    return v / np.linalg.norm(v, axis=-1, keepdims=True).clip(1e-8)


def direction(v):
    check(
        v.ndim == 3 and v.shape[1] == 3 and np.isfinite(v).all(),
        "invalid representation",
    )
    u = unit(v.astype(float))
    both = (u[:, 0:1] * u[:, 1:]).sum(2)
    scale = np.linalg.norm(v, axis=2)
    # Use the actual projection as well as the angle so a tiny prediction
    # cannot acquire strong influence just from its direction.
    return np.column_stack(
        (
            both,
            abs(both),
            both[:, 0] - both[:, 1],
            both * scale[:, 1:],
            both * scale[:, :1],
        )
    )


def extra(r, name):
    if name == "plain":
        return np.empty((len(r["control"]), 0))
    vals = [r["control"]]
    if name in ("magnitude", "aligned"):
        vals.append(r["magnitude"])
    if name == "aligned":
        vals.append(direction(r["deltas"]))
    check(name in RULES, "unknown gate")
    return np.column_stack(vals).astype(float)


def probabilities(d, m):
    x = extra(d, m["name"])
    z = np.column_stack([d["plain"], ((x - m["mean"]) / m["scale"]).clip(-4, 4)])
    p = sigmoid(z @ m["weights"])
    return p, p / (d["plain"] @ m["cost"]).clip(0.25, 2.0)


def fit(d, name):
    cal = d["group"] % 4 == 0
    train = d["need"] & ~cal
    x = extra(d, name)
    mean = x[train].mean(0)
    scale = x[train].std(0).clip(1e-5)
    raw = d["plain"][train]
    z = np.column_stack((raw, ((x[train] - mean) / scale).clip(-4, 4)))
    ridge = np.r_[0.1, np.full(raw.shape[1] - 1, 6.0), np.full(x.shape[1], 16.0)]
    target = d["gap"][train] >= MARGIN
    w = logistic(z, target, ridge)
    resource = (d["deep"] - d["cheap"])[train]
    response = (resource / resource.mean(0)).mean(1)
    cost = np.linalg.solve(
        raw.T @ raw + np.diag(ridge[: raw.shape[1]]), raw.T @ response
    )
    model = dict(
        name=name,
        mean=mean.tolist(),
        scale=scale.tolist(),
        weights=w.tolist(),
        cost=cost.tolist(),
        training=int(train.sum()),
        positives=int(target.sum()),
    )
    p = probabilities(d, model)[1]
    cutoff, report = calibrate(
        p[cal],
        *(d[k][cal] for k in ("allowed", "forced", "need", "cheap", "deep", "five")),
    )
    return dict(**model, cutoff=cutoff, calibration=report)


def route(d, model):
    p, priority = probabilities(d, model)
    go = d["forced"] | (d["need"] & (priority >= model["cutoff"]))
    return p, go


def geometry(d):
    # Exact leave-one-out mean similarity to every OTHER forecast within
    # each ordered action family. Never swap an action with itself.
    v = d["deltas"].astype(float)
    active = d["live"] & (np.linalg.norm(v, axis=2) > 1e-5).all(1)
    u = unit(v[active])
    categories = d["family"][active]
    matched = (u[:, :1] * u[:, 1:]).sum(2)
    valid = np.zeros(len(u), bool)
    alternative = np.zeros_like(matched)
    for key in np.unique(categories):
        ids = categories == key
        if ids.sum() <= 1:
            continue
        valid |= ids
        prior = (u[ids, 1:].sum(0) - u[ids, 1:]) / (ids.sum() - 1)
        alternative[ids] = (prior * u[ids, :1]).sum(2)
    check(valid.any(), "no exchangeable actions")
    return dict(
        n=int(valid.sum()),
        identical_or_terminal=int((~active).sum()),
        unmatched=int((~valid).sum()),
        matched=matched[valid].mean(0).tolist(),
        shuffled=alternative[valid].mean(0).tolist(),
        difference=(matched[valid] - alternative[valid]).mean(0).tolist(),
    )


def report(d, models, prior):
    y, g = d["gain"], d["group"]
    eligible = d["need"]
    target = d["gap"] >= MARGIN
    total = d["five"].sum(0)
    used = {}
    policies = {}
    scores = dict(
        deal=d["deal"],
        turn=d["turn"],
        seat=d["seat"],
        group=g,
        gain=y,
        depth=d["depth"],
        eligible=eligible,
    )
    for name, m in models.items():
        p, go = route(d, m)
        keep = go & target
        charge = np.where(go[:, None], d["deep"], d["cheap"]) * d["allowed"][:, None]
        scores[name + "_p"] = p
        scores[name + "_advance"] = go
        scores[name + "_keep"] = keep
        scores[name + "_charge"] = charge
        used[name] = keep
        correct = np.where(target, p, 1 - p).clip(1e-12, 1.0)
        loss = -np.log(correct[eligible]).mean()
        rescues = keep & (y > 0)
        harms = keep & (y < 0)
        counts = charge.sum(0)
        policies[name] = dict(
            extended=int(go.sum()),
            recommended=int(keep.sum()),
            rescues=int(rescues.sum()),
            lost=int(harms.sum()),
            rescued_deals=len(np.unique(d["deal"][rescues])),
            harmed_deals=len(np.unique(d["deal"][harms])),
            net=float(y[keep].sum()),
            turns=int(counts[0]),
            prompts=int(counts[1]),
            relative=(counts / total).tolist(),
            within_budget=bool((counts <= total).all()),
            log_loss=float(loss),
        )
    variants = {}
    for arm, ctrl in (
        ("aligned", "magnitude"),
        ("aligned", "plain"),
        ("magnitude", "scores"),
        ("scores", "plain"),
        ("aligned", "switch"),
    ):
        diff = y * (
            used[arm].astype(float) - (prior if ctrl == "switch" else used[ctrl])
        )
        variants[arm + "_vs_" + ctrl] = dict(
            net=float(diff.sum()),
            interval95=bootstrap(g, diff),
            improved=int((diff > 0).sum()),
            worse=int((diff < 0).sum()),
        )
    return (
        dict(
            checks=len(y),
            groups=len(np.unique(g)),
            eligible=int(eligible.sum()),
            baseline_cost=total.tolist(),
            geometry=geometry(d),
            policies=policies,
            comparisons=variants,
        ),
        scores,
    )


def run(a, follow):
    out = register(a)
    source = a / "alignment/result.json"
    if follow:
        while not source.exists():
            time.sleep(10)
    train = read(a, START, SPLIT)
    fitted = {k: fit(train, k) for k in RULES}
    manifest(out / "weights", dict(plan=digest(out / "settings.json"), models=fitted))
    for k, m in fitted.items():
        print(k, m["training"], m["positives"], m["calibration"]["used"], flush=True)
    checkset = read(a, SPLIT, LIMIT)
    check(
        not np.intersect1d(train["group"], checkset["group"]).size
        and not np.intersect1d(train["deal"], checkset["deal"]).size,
        "train overlap",
    )
    f = a / "triage/predictions.npz"
    check(
        digest(f) == load(a / "triage/result.json")["predictions"], "changed baseline"
    )
    with np.load(f, allow_pickle=False) as ref:
        check(
            np.array_equal(ref["selective"], checkset["gap"])
            and np.array_equal(ref["horizon"], checkset["depth"])
            and np.array_equal(ref["y"], checkset["gain"]),
            "different teacher",
        )
        prior = ref["switch_kept"]
    result, pred = report(
        checkset, load(out / "weights/settings.json")["models"], prior
    )
    np.savez_compressed(out / "scores.npz", **pred)
    output = dict(
        **result,
        plan=digest(out / "settings.json"),
        weights=digest(out / "weights/settings.json"),
        scores=digest(out / "scores.npz"),
        source=digest(source),
    )
    (out / "result.tmp").write_text(json.dumps(output, indent=2) + "\n")
    (out / "result.tmp").replace(out / "result.json")
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    a = Path(sys.argv[1])
    if "--register-only" in sys.argv:
        register(a)
    else:
        run(a, "--follow" in sys.argv)
