"""Compare forecasts with and without earlier same-turn actions on training deals."""

from pathlib import Path
import json, sys, time
import numpy as np
from jepa_memory import ARMS, FIRST, LIMIT, SPLIT, validate
from jepa_memory_kernel import RULES, inputs, fit_head, score, PENALTIES, FOLDS
from jepa_swing import Panel, select
from jepa_swing_study import data, joined
from jepa_frontier import load, check, digest
from jepa_worlds import manifest

HERE = Path(__file__).resolve().parent


def register(a):
    out = a / "memory-study"
    before = load(a / "memory/settings.json")
    for k, h in before["code"].items():
        check(h == digest(a / "v100" / k), "changed history")
    check(
        before["vectors"] == digest(a / "swing-vectors/result.json")
        and before["split"] == [8, 24, 38],
        "changed backing data",
    )
    manifest(
        out,
        dict(
            prior=digest(a / "memory/settings.json"),
            code={p.name: digest(p) for p in sorted(HERE.glob("*.py"))},
            helpers={
                k: digest(a / "v84" / k)
                for k in (
                    "jepa_swing.py",
                    "jepa_swing_study.py",
                    "jepa_swing_vectors.py",
                    "jepa_card_player.py",
                    "jepa_transformer.py",
                    "jepa_features.py",
                    "jepa_worlds.py",
                    "jepa_deltas.py",
                    "jepa_boundaries.py",
                    "jepa_frontier.py",
                    "network.py",
                )
            },
            controls={
                k: digest(a / k / "result.json")
                for k in (
                    "swing-study",
                    "resample",
                    "repeat-panel",
                    "breadth",
                    "long-paths",
                )
            },
            main=before["test"],
            kernels=list(RULES),
            design="Current is the normalized signed future difference at one and three turns. Kind adds its outer product with one of three prior action flags. Memory adds its outer product with the prior normalized signed forecast. The earlier forecast contrasts the move actually played with passing. Missing prior contributes zero in both interactions. No horizon is inferred from the game outcome.",
            fit="Fit conditional logistic regression on changed winners in shards 8 to 23. Tune each L2 penalty on grouped folds. Freeze all heads before scoring shards 24 to 37. Compare against archived current scores to 0.00005. The old study reused these training check outcomes.",
            penalties=list(PENALTIES),
            folds=FOLDS,
            metrics="Use all changed winners for direction loss. Resample whole unordered matchups with replacement 12000 times. Secondary counts include all 2388 comparisons with zero outcome change worth zero. Use the same opportunity mask and resampled search votes as the earlier study. No claims of playing strength.",
        ),
    )
    return out


def dataset(a, report, start, end):
    check((start, end) in ((FIRST, SPLIT), (SPLIT, LIMIT)), "bad split")
    d = data(a, load(a / "swing-vectors/result.json"), start, end)
    collected = []
    for j in range(start, end):
        p = a / f"memory/{j:03}.npz"
        check(digest(p) == report["files"][p.name], "different prior")
        with np.load(p, allow_pickle=False) as z:
            validate(z, report["plan"])
            collected.append({k: z[k] for k in (*ARMS, "ids", "meta")})
    check(
        np.array_equal(np.concatenate([r["ids"] for r in collected]), d["ids"]),
        "different menu",
    )
    for k in (*ARMS, "meta"):
        d[k] = np.concatenate([r[k] for r in collected])
    return d


def project(d, arm, selected):
    return inputs(
        d[arm + "_delta"][selected, 1:], d[arm][selected], d["meta"][selected, 2]
    )


def counts(d):
    m = d["meta"]
    changed = d["y"] != 0
    remembered = m[:, 2] > 0
    return dict(
        decisions=len(m),
        matched=int(remembered.sum()),
        changed=int(changed.sum()),
        matched_changed=int((changed & remembered).sum()),
        groups=len(np.unique(d["group"])),
        targets=int((m[:, 3] > 0).sum()),
        missing=int((m[:, 3] == 1).sum()),
        cast_before_missing=int(((m[:, 3] == 1) & (m[:, 2] == 2)).sum()),
    )


def save_once(file, items):
    if file.exists():
        with np.load(file, allow_pickle=False) as z:
            check(
                set(z) == set(items)
                and all(np.array_equal(z[k], v) for k, v in items.items()),
                "changed estimates",
            )
        return
    with file.with_suffix(".tmp").open("wb") as f:
        np.savez(f, **items)
    file.with_suffix(".tmp").replace(file)


def run(a, out):
    plan = digest(out / "settings.json")
    report = load(a / "memory/result.json")
    check(
        report["plan"] == load(out / "settings.json")["prior"]
        and len(report["files"]) == 30,
        "wrong extraction",
    )
    fit = dataset(a, report, FIRST, SPLIT)
    take = fit["y"] != 0
    check(len(take) == 2838 and take.sum() == 216, "bad fit")
    banks = {arm: project(fit, arm, take) for arm in ARMS}
    heads = {}
    for arm, bank in banks.items():
        for rule in RULES:
            heads[arm + "_" + rule] = fit_head(
                bank, fit["y"][take], fit["group"][take], rule
            )
    basis = out / "basis.npz"
    save_once(
        basis,
        {
            arm + "_" + k: val
            for arm, bank in banks.items()
            for k, val in zip(("x", "h", "k"), bank)
        },
    )
    manifest(
        out / "heads",
        dict(
            plan=plan,
            source=digest(a / "memory/result.json"),
            basis=digest(basis),
            models=heads,
        ),
    )
    print("locked", counts(fit), flush=True)
    d = dataset(a, report, SPLIT, LIMIT)
    check(
        len(d["y"]) == 2388
        and np.count_nonzero(d["y"]) == 201
        and not set(fit["group"]) & set(d["group"])
        and not set(fit["deal"]) & set(d["deal"]),
        "overlap",
    )
    panel = Panel(d["y"], d["group"], d["deal"])
    check(panel.groups == 110, "different check matchups")
    five, stop = joined(a, d)
    old = a / "swing-study/predictions.npz"
    check(
        digest(old) == load(a / "swing-study/result.json")["predictions"],
        "different control",
    )
    with np.load(old, allow_pickle=False) as z:
        check(
            all(
                np.array_equal(d[k], z[k])
                for k in ("ids", "y", "turn", "deal", "slots", "group", "seat")
            )
            and np.array_equal(five, z["five"])
            and np.array_equal(stop, z["stop"]),
            "different controls",
        )
        allowed = z["allowed"]
        expected = {k: z[k + "_future"] for k in ARMS}
    check(not np.any((five | stop) & ~allowed), "ineligible proposals")
    values = {}
    info = {}
    changes = {}
    checks = {}
    for arm in ARMS:
        query = project(d, arm, slice(None))
        for rule in RULES:
            key = arm + "_" + rule
            p = values[key] = score(query, banks[arm], heads[key])
            if rule == "current":
                err = checks[arm] = float(np.max(np.abs(p - expected[arm])))
                check(err < 5e-5, "control mismatch")
            v = info[key] = panel.metrics(p)
            v["penalty"] = heads[key]["penalty"]
            v["vs_current"] = panel.compare(p, values[arm + "_current"])
            for view in ("direct", "resolve", "veto"):
                mask = allowed & select(five, stop, p, view)
                ref = allowed & select(five, stop, values[arm + "_current"], view)
                item = v[view] = panel.vote(mask, five)
                item["vs_current"] = panel.diff(d["y"] * (mask.astype(int) - ref))
                item["gained"] = int((((mask.astype(int) - ref) * d["y"]) > 0).sum())
                item["lost"] = int((((mask.astype(int) - ref) * d["y"]) < 0).sum())
            print(
                key,
                round(v["log_loss"], 6),
                v["direct"]["net"],
                v["resolve"]["net"],
                v["veto"]["net"],
                flush=True,
            )
    for arm in ARMS:
        changes[arm + "_memory_vs_kind"] = panel.compare(
            values[arm + "_memory"], values[arm + "_kind"]
        )
    changes["memory_vs_supervised"] = panel.compare(
        values["jepa_memory"], values["control_memory"]
    )
    dest = out / "predictions.npz"
    save_once(
        dest,
        dict(
            **values,
            ids=d["ids"],
            meta=d["meta"],
            group=d["group"],
            deal=d["deal"],
            y=d["y"],
            five=five,
            stop=stop,
            allowed=allowed,
        ),
    )
    result = dict(
        plan=plan,
        source=digest(a / "memory/result.json"),
        basis=digest(basis),
        heads=digest(out / "heads/settings.json"),
        predictions=digest(dest),
        fit=counts(fit),
        test=counts(d),
        control_error=checks,
        primary=info["jepa_memory"]["vs_current"],
        contrasts=changes,
        methods=info,
    )
    p = out / "result.json"
    if p.exists():
        check(load(p) == result, "changed result")
    else:
        p.with_suffix(".tmp").write_text(json.dumps(result, indent=2, allow_nan=False))
        p.with_suffix(".tmp").replace(p)
    print("checked", result["test"], result["primary"], flush=True)


if __name__ == "__main__":
    a = Path(sys.argv[1])
    only = "--register-only" in sys.argv
    check(only or (a / "memory-study/settings.json").is_file(), "register first")
    out = register(a)
    if not only:
        if "--follow" in sys.argv:
            while not (a / "memory/result.json").is_file():
                time.sleep(10)
        run(a, out)
