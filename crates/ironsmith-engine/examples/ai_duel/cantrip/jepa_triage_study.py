"""Compare broad, shallow previews with a narrow five-turn search on training pairs."""

from pathlib import Path
import json, sys, time
import numpy as np

from jepa_frontier import check, load, digest
from jepa_extension_fit import collect
from jepa_extension_audit import estimates
from jepa_extension_random import bootstrap
from jepa_extension import MARGIN, evaluate, work
from jepa_long_paths import SPLIT, LIMIT
from jepa_triage import train, extend, BUDGET, RULES
from jepa_worlds import manifest


def register(a):
    d = a / "triage"
    config = load(a / "extension/result.json")
    spec = load(a / "extension/settings.json")
    src = a / "long-paths/result.json"
    check(
        config["source"] == digest(src)
        and config["weights"] == digest(a / "extension/weights/settings.json")
        and spec["control"] == digest(a / "path-fit-38/weights/settings.json")
        and config["plan"] == digest(a / "extension/settings.json"),
        "changed models",
    )
    plan = dict(
        models=[config["weights"], spec["control"]],
        source=digest(src),
        breadth=digest(a / "breadth/settings.json"),
        code={
            k: digest(Path(__file__).with_name(k))
            for k in (
                "jepa_breadth.py",
                "jepa_triage.py",
                "jepa_triage_study.py",
                "jepa_extension.py",
                "jepa_extension_audit.py",
                "jepa_extension_fit.py",
                "jepa_extension_random.py",
                "jepa_path_screen.py",
                "jepa_path_value.py",
                "jepa_reversal.py",
            )
        },
        budget=BUDGET,
        margin=MARGIN,
        cap=160,
        primary="Rescue per estimated cost versus selective depth on the resources shortlist. Positive net improvement and both resource totals at most fixed five on the shortlist.",
        secondary="Switch imitation, first-turn Guide difference, expectation under matched random extension, and full computation on expanded menus. Paired 95% intervals resample unordered matchups.",
        calibration="Shards 0 to 23. Keep matchup ids divisible by four for threshold only. Target 95 percent of active branch turns and encoded prompts. Score 24 through 37 only after locking.",
        scope="Exploratory on a previously studied training split. One recorded alternative per fork. No shared continuations, extra verification sample, live menu deduplication or game budget. The prompt cap approximates callback limits for scores. Work charges full requested depth until game end.",
    )
    check(
        plan["code"]["jepa_breadth.py"] == load(a / "breadth/settings.json")["program"],
        "different menu collector",
    )
    manifest(d, plan)
    return plan


def gather(a, report, indices, start, end):
    d = collect(a, report, indices)
    with np.load(a / "breadth/moves.npz", allow_pickle=False) as f:
        for name in ("deal", "turn", "seat", "y"):
            check(np.array_equal(d[name], f[name][start:end]), "misaligned records")
        return d, f["kind"][start:end], f["admitted"][start:end]


def summary(d, k, allowed, v, r, teacher, rules):
    x, t, c, g = d["x"], d["end"], d["cost"], d["group"]
    main = k == "resources"
    extra = np.isin(k, ["cast", "land", "pass"])
    h, _ = evaluate(x, t, teacher)
    deep = work(t, c, h)[:, :2]
    fixed = work(t, c, 5)[:, :2]
    preview = work(t, c, 1)[:, :2]
    ref = fixed * main[:, None]
    total = ref.sum(0)
    baseline = main & (v >= MARGIN)
    y = d["y"][:, 1] - d["y"][:, 0]
    check(
        np.isin(y, (-1, 0, 1)).all() and np.all((main | extra) <= allowed),
        "invalid panel",
    )
    output = {}
    scores = dict(
        deal=d["deal"],
        turn=d["turn"],
        seat=d["seat"],
        group=g,
        horizon=h,
        selective=v,
        five=r,
        y=y,
    )

    def change(w):
        return dict(net=float(w.sum()), interval=bootstrap(g, w))

    def stats(name, active, used, values):
        keep = active & (values >= MARGIN)
        scores[name + "_kept"] = keep
        scores[name + "_cost"] = used
        rescued = keep & (y == 1)
        lost = keep & (y == -1)
        cost = used.sum(0)
        delta = y * (keep.astype(float) - baseline)
        output[name] = dict(
            recommended=int(keep.sum()),
            rescues=int(rescued.sum()),
            harms=int(lost.sum()),
            net=int(y[keep].sum()),
            rescued_deals=len(np.unique(d["deal"][rescued])),
            harmed_deals=len(np.unique(d["deal"][lost])),
            vs_selective=change(delta),
            turns=int(cost[0]),
            prompts=int(cost[1]),
            relative=(cost / total).tolist(),
            within_budget=bool((cost <= total).all()),
        )
        return keep

    stats("fixed-main", main, ref, r)
    stats("selective-main", main, deep * main[:, None], v)
    stats("selective-plus", main | extra, deep * (main | extra)[:, None], v)
    stats("selective-all", allowed, deep * allowed[:, None], v)
    stats("fixed-all", allowed, fixed * allowed[:, None], r)
    mandatory = allowed & t[:, :, 0].any(1)
    optional = allowed & ~mandatory & (h > 1)
    minimum = np.where(mandatory[:, None], deep, preview) * allowed[:, None]
    pool = ((deep - preview) * optional[:, None]).sum(0)
    for name, p in rules.items():
        go = extend(x[:, :, :1], t[:, :, :1], p) & allowed
        check(
            np.all(go == (extend(x, t, p) & allowed))
            and np.all(go <= (mandatory | optional))
            and np.all(mandatory <= go),
            "lookahead",
        )
        costs = np.where(go[:, None], deep, preview) * allowed[:, None]
        chosen = stats(name, go, costs, v)
        alpha = float(np.min((costs - minimum).sum(0) / pool))
        random = (mandatory.astype(float) + alpha * optional) * (v >= MARGIN)
        output[name].update(
            extended=int(go.sum()),
            random_prob=alpha,
            random_net=float(y @ random),
            vs_random=change(y * (chosen - random)),
        )
        scores[name + "_extend"] = go
    segments = {}
    for key, mask in (
        ("main", main),
        ("extra", extra),
        ("remaining", ~(main | extra)),
        ("excluded", ~allowed),
    ):
        a, b = (v >= MARGIN) & mask, (r >= MARGIN) & mask
        segments[key] = dict(
            pairs=int(mask.sum()),
            possible=int(((y == 1) & mask).sum()),
            selective=int(y[a].sum()),
            five=int(y[b].sum()),
            change=change(y * (a.astype(float) - b)),
        )
    return (
        dict(
            decisions=len(g),
            groups=len(np.unique(g)),
            deals=len(np.unique(d["deal"])),
            segments=segments,
            methods=output,
        ),
        scores,
    )


def run(a, follow):
    plan = register(a)
    dest = a / "triage"
    source = a / "breadth/result.json"
    while follow and not source.exists():
        time.sleep(6)
    menus = load(source)
    check(
        menus["plan"] == plan["breadth"]
        and menus["data"] == digest(a / "breadth/moves.npz"),
        "modified menus",
    )
    s = menus["train"]
    report = load(a / "long-paths/result.json")
    teacher = load(a / "extension/weights/settings.json")["model"]
    ref = load(a / "path-fit-38/weights/settings.json")["models"]["static-5"]
    tr, kind, admitted = gather(a, report, range(SPLIT), 0, s)
    gap = estimates(tr, teacher, ref, plan["cap"])[0]
    rules = {
        name: train(tr, kind == "resources", admitted, teacher, gap, name)
        for name in RULES
    }
    manifest(
        dest / "weights", dict(settings=digest(dest / "settings.json"), rules=rules)
    )
    for key, value in rules.items():
        print(key, value["calibration"], flush=True)
    rules = load(dest / "weights/settings.json")["rules"]
    d, k, allowed = gather(a, report, range(SPLIT, LIMIT), s, None)
    check(
        not np.intersect1d(tr["group"], d["group"]).size
        and not np.intersect1d(tr["deal"], d["deal"]).size
        and len(tr["deal"]) + len(d["deal"]) == menus["total"],
        "training overlap",
    )
    v, r, *_ = estimates(d, teacher, ref, plan["cap"])
    row, scores = summary(d, k, allowed, v, r, teacher, rules)
    check(
        sum(
            row["segments"][name]["change"]["net"]
            for name in ("main", "extra", "remaining")
        )
        == load(a / "extension/audit.json")["caps"][str(plan["cap"])]["net"],
        "accounting mismatch",
    )
    np.savez_compressed(dest / "predictions.npz", **scores)
    result = dict(
        plan=digest(dest / "settings.json"),
        data=digest(source),
        weights=digest(dest / "weights/settings.json"),
        predictions=digest(dest / "predictions.npz"),
        **row
    )
    (dest / "result.tmp").write_text(json.dumps(result, indent=2) + "\n")
    (dest / "result.tmp").replace(dest / "result.json")
    for k, r in row["methods"].items():
        print(
            k,
            r["rescues"],
            r["harms"],
            r["net"],
            r["relative"],
            r["vs_selective"],
            r.get("vs_random"),
            flush=True,
        )


if __name__ == "__main__":
    a = Path(sys.argv[1])
    if "--register-only" in sys.argv:
        register(a)
    else:
        run(a, "--follow" in sys.argv)
