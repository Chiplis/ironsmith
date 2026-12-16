"""Independently reconstruct the direction screen and compare rankings at shared work limits."""

from pathlib import Path
import hashlib, json, sys, time
import numpy as np

RULES = ("plain", "scores", "magnitude", "aligned")
SHARES = (0.5, 0.75, 1.0)
HERE = Path(__file__).parent


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def read(path):
    return json.loads(path.read_bytes())


def check(ok, reason):
    if not ok:
        raise ValueError(reason)


def write(path, obj):
    if path.exists():
        check(read(path) == obj, "changed audit")
    else:
        tmp = path.with_suffix(".tmp")
        tmp.write_text(json.dumps(obj, indent=2, allow_nan=False) + "\n")
        tmp.replace(path)


def register(a):
    out = a / "alignment-audit"
    out.mkdir(exist_ok=True)
    plan = dict(
        code={
            k: sha(HERE / k)
            for k in ("jepa_alignment_audit.py", "test_jepa_alignment_audit.py")
        },
        inputs={
            k: sha(a / k)
            for k in (
                "alignment-study/settings.json",
                "alignment/settings.json",
                "triage/result.json",
                "breadth/result.json",
                "long-paths/result.json",
            )
        },
        audit="Rebuild all four routes, votes, work counts, outcomes and directional score inputs from first checkpoints and archived embeddings. Check the reported primary contrast.",
        diagnostic="Descriptive ranking only. After forced continuations and previews, assign the same fraction of both remaining five-turn budgets in priority order. Interpolate at the first unaffordable tie group. Use no result labels or vote strengths to rank. Counts exclude inference. This uses measured future work and is unsuitable as a live rule.",
        fractions=list(SHARES),
    )
    write(out / "settings.json", plan)
    return out


def ranked(priority, need, extra, room):
    """Longest affordable prefix. A fractional tie means its expected contribution."""
    check(
        priority.shape == need.shape == (len(extra),)
        and need.dtype == bool
        and extra.shape == (len(need), 2)
        and np.isfinite(priority).all()
        and np.isfinite(extra).all()
        and np.all(extra >= 0)
        and np.shape(room) == (2,)
        and np.isfinite(room).all()
        and np.all(room >= 0),
        "invalid budget",
    )
    ids = np.flatnonzero(need)
    shares = np.zeros(len(need))
    if not len(ids):
        return shares
    ids = ids[np.argsort(-priority[ids], kind="stable")]
    starts = np.flatnonzero(np.r_[True, np.diff(priority[ids]) != 0])
    bill = np.add.reduceat(extra[ids], starts, axis=0).astype(float)
    spent = bill.cumsum(0)
    over = np.flatnonzero((spent > room).any(1))
    if not len(over):
        shares[ids] = 1
        return shares
    k = over[0]
    begin = starts[k]
    end = starts[k + 1] if k + 1 < len(starts) else len(ids)
    shares[ids[:begin]] = 1
    remaining = room - (spent[k - 1] if k else 0)
    charge = bill[k]
    shares[ids[begin:end]] = np.min(remaining[charge > 0] / charge[charge > 0])
    check(
        np.all(shares @ extra <= room + 1e-7) and np.all((shares >= 0) & (shares <= 1)),
        "allocation",
    )
    return shares


def first_scores(x):
    v = x[:, :, 0].astype(float)
    diff = v[:, 1] - v[:, 0]
    a, b = v.mean(2).T
    arcs = np.arcsinh(diff * 40)
    tied = np.max(abs(diff), axis=1) <= 1e-6
    return (
        np.column_stack(
            (
                np.ones(len(x)),
                arcs,
                abs(arcs),
                np.tanh(diff * 100),
                np.log1p(50 * np.ptp(diff, axis=1)),
                tied,
                a,
                abs(2 * a - 1),
                np.ptp(v[:, 0], axis=1),
                np.ptp(v[:, 1], axis=1),
                diff.min(1) > 0,
                diff.max(1) < 0,
                1 - abs(2 * a - 1),
                1 - abs(2 * b - 1),
                abs(b - a),
                np.arcsinh((b - a) * 40),
                abs(np.arcsinh((b - a) * 40)),
                np.ptp(v, axis=2).mean(1),
                abs(a + b - 1),
            )
        ),
        tied,
    )


def direction(deltas):
    v = deltas.astype(float)
    lengths = np.sqrt((v * v).sum(2))
    scale = np.linalg.norm(deltas, axis=2)
    dots = np.einsum("ij,ikj->ik", v[:, 0], v[:, 1:])
    dots /= np.maximum(lengths[:, 0:1], 1e-8) * np.maximum(lengths[:, 1:], 1e-8)
    return np.column_stack(
        (
            dots,
            abs(dots),
            dots[:, 0] - dots[:, 1],
            dots * scale[:, 1:],
            dots * scale[:, 0:1],
        )
    )


def predict(base, data, model):
    name = model["name"]
    check(name in RULES, "unknown route")
    cols = [base]
    if name != "plain":
        aux = [data["control"]]
        if name != "scores":
            aux.append(data["magnitude"])
        if name == "aligned":
            aux.append(direction(data["deltas"]))
        cols.append(
            np.clip((np.column_stack(aux) - model["mean"]) / model["scale"], -4, 4)
        )
    logodds = np.column_stack(cols) @ model["weights"]
    p = 1 / (1 + np.exp(-np.clip(logodds, -50, 50)))
    return p, p / np.clip(base @ model["cost"], 0.25, 2)


def load_parts(root, keys, offset):
    pieces = []
    for j in range(24, 38):
        f = root / f"{j:03}.npz"
        item = keys[j - offset]
        check(sha(f) == item["sha"] and item.get("shard", j) == j, "wrong shard")
        with np.load(f, allow_pickle=False) as z:
            check(len(z["deal"]) == item["count"], "missing positions")
            pieces.append(dict(z))
    return {k: np.concatenate([r[k] for r in pieces]) for k in pieces[0]}


def cost(path, h):
    done = path["end"]
    active = np.ones_like(done)
    active[:, :, 1:] = ~done[:, :, :-1]
    steps = (
        np.arange(done.shape[2])[None, None, :]
        < np.broadcast_to(h, (len(done),))[:, None, None]
    )
    return np.column_stack(
        ((steps & active).sum((1, 2)), (steps * path["cost"]).sum((1, 2)))
    ).astype(float)


def audit(a):
    study = a / "alignment-study"
    res = read(study / "result.json")
    for field, path in (
        ("plan", "settings.json"),
        ("scores", "scores.npz"),
        ("weights", "weights/settings.json"),
        ("source", "../alignment/result.json"),
    ):
        check(res[field] == sha(study / path), "invalid study " + field)
    spec = read(study / "settings.json")
    check(
        spec["reference"] == sha(a / "triage/result.json")
        and spec["inputs"] == sha(a / "alignment/settings.json")
        and spec["menus"] == sha(a / "breadth/moves.npz")
        and spec["margin"] == 0.032,
        "different control",
    )
    weights = read(study / "weights/settings.json")
    check(
        weights["plan"] == res["plan"] and set(weights["models"]) == set(RULES),
        "wrong models",
    )
    check(
        sha(a / "triage/predictions.npz")
        == read(a / "triage/result.json")["predictions"],
        "wrong baseline",
    )
    with np.load(a / "triage/predictions.npz", allow_pickle=False) as z:
        ref = dict(z)
    with np.load(study / "scores.npz", allow_pickle=False) as z:
        scores = dict(z)
    with np.load(a / "breadth/moves.npz", allow_pickle=False) as z:
        start = read(a / "breadth/result.json")["train"]
        menu = {k: z[k][start:] for k in ("deal", "seat", "turn", "admitted", "kind")}
    src = read(a / "alignment/result.json")
    check(src["plan"] == spec["inputs"] and src["count"] == 5226, "different sample")
    data = load_parts(a / "alignment", src["parts"], 8)
    path = load_parts(a / "long-paths", read(a / "long-paths/result.json")["parts"], 0)
    for k in ("deal", "seat", "turn", "group"):
        for rows in (ref, scores, menu, data):
            check(
                (k == "group" and k not in rows) or np.array_equal(rows[k], path[k]),
                "row id " + k,
            )
    y = path["y"][:, 1] - path["y"][:, 0]
    check(
        len(y) == 2388
        and np.array_equal(y, ref["y"])
        and np.array_equal(y, scores["gain"]),
        "labels",
    )
    raw, tied = first_scores(path["x"])
    allowed = menu["admitted"]
    ended = path["end"][:, :, 0].any(1)
    forced = allowed & ended
    need = allowed & ~ended & ~tied
    check(
        np.array_equal(need, scores["eligible"])
        and np.array_equal(~ended, data["live"])
        and np.array_equal(scores["depth"], ref["horizon"]),
        "wrong eligibility",
    )
    yes = ref["selective"] >= 0.032
    deep = cost(path, ref["horizon"])
    preview = cost(path, 1)
    reference = cost(path, 5)[menu["kind"] == "resources"].sum(0)
    minimum = (np.where(forced[:, None], deep, preview) * allowed[:, None]).sum(0)
    room = reference - minimum
    check(
        np.all(room > 0) and np.array_equal(reference, res["baseline_cost"]),
        "incorrect budget",
    )
    routes = {}
    comparisons = {}
    for name in RULES:
        m = weights["models"][name]
        check(name == m["name"], "model name")
        p, index = predict(raw, data, m)
        go = forced | (need & (index >= m["cutoff"]))
        keep = go & yes
        charge = np.where(go[:, None], deep, preview) * allowed[:, None]
        check(
            np.allclose(p, scores[name + "_p"], atol=1e-9, rtol=0)
            and np.array_equal(go, scores[name + "_advance"])
            and np.array_equal(keep, scores[name + "_keep"])
            and np.array_equal(charge, scores[name + "_charge"]),
            "different routing " + name,
        )
        rec = res["policies"][name]
        check(
            np.array_equal(charge.sum(0), [rec["turns"], rec["prompts"]])
            and rec["net"] == y[keep].sum()
            and rec["rescues"] == sum(y[keep] > 0)
            and rec["lost"] == sum(y[keep] < 0)
            and rec["within_budget"] == bool((charge.sum(0) <= reference).all()),
            "different metrics",
        )
        routes[name] = keep
        table = []
        for share in SHARES:
            take = ranked(index, need, deep - preview, room * share)
            spend = minimum + take @ (deep - preview)
            votes = (take + forced) * yes
            table.append(
                dict(
                    share=share,
                    work=spend.tolist(),
                    expected_net=float(votes @ y),
                    rescues=float(votes[y > 0].sum()),
                    harms=float(votes[y < 0].sum()),
                )
            )
        comparisons[name] = table
    diff = y * (routes["aligned"].astype(float) - routes["magnitude"])
    group = np.unique(path["group"], return_inverse=True)[1].reshape(-1)
    per_group = np.bincount(group, weights=diff)
    check(len(per_group) == 110, "wrong bootstrap unit")
    rng = np.random.default_rng(9221)
    samples = rng.choice(per_group, (5000, len(per_group))).sum(1)
    c = res["comparisons"]["aligned_vs_magnitude"]
    check(
        np.array_equal(c["interval95"], np.quantile(samples, [0.025, 0.975]))
        and c["net"] == diff.sum(),
        "primary comparison",
    )
    return dict(
        study=sha(study / "result.json"),
        verified=len(y),
        groups=len(per_group),
        changed_votes=int((routes["aligned"] != routes["magnitude"]).sum()),
        changed_results=int((diff != 0).sum()),
        minimum=minimum.tolist(),
        reference=reference.tolist(),
        diagnostic=comparisons,
    )


if __name__ == "__main__":
    root = Path(sys.argv[1])
    out = register(root)
    if "--register-only" not in sys.argv:
        if "--follow" in sys.argv:
            while not (root / "alignment-study/result.json").exists():
                time.sleep(30)
        result = dict(plan=sha(out / "settings.json"), **audit(root))
        write(out / "result.json", result)
        print(result)
