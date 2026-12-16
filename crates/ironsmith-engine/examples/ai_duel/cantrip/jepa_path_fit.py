"""Compare temporal pooling on original v115 decisions with an unordered matchup split."""

import argparse
import json
from pathlib import Path

import numpy as np
from jepa_contrast import groups
from jepa_features import digest
from jepa_paths import LIMIT, SPLIT, STEPS, spec
from jepa_path_value import PENALTIES, control, fit, score, inputs
from jepa_reversal import evaluate
from jepa_worlds import manifest

DEPTHS = (3, 5)
MARGIN = 0.032


def load(path):
    return json.loads(path.read_text())


def register(root, folder, out):
    data = spec(root)
    if (
        data != load(folder / "settings.json")
        or LIMIT != 38
        or SPLIT != 24
        or STEPS != 5
    ):
        raise ValueError("wrong path collection")
    groups(data["shards"], SPLIT)
    plan = dict(
        schema=1,
        paths=digest(folder / "settings.json"),
        limit=LIMIT,
        split=SPLIT,
        depths=list(DEPTHS),
        penalties=list(PENALTIES),
        margin=MARGIN,
        primary="MSE of the action advantage at three boundaries, adaptive minus two-point Guide, all check decisions",
        secondary="Net rescues at fixed margin. Compare to uniform pooling and to static fitted weights. Five boundaries for cost sensitivity.",
        sampling="All successful original decisions, with one outcome per continuation. No forecast before an early finish receives an outcome label as input.",
        grouping="4-fold CV by unordered matchup on first 24 shards only, 5000 matched bootstrap replicates over other matchups",
        code={
            name: digest(Path(__file__).with_name(name))
            for name in (
                "jepa_path_fit.py",
                "jepa_path_value.py",
                "jepa_paths.py",
                "jepa_contrast.py",
                "jepa_reversal.py",
            )
        },
    )
    manifest(out, plan)
    return plan


def read_parts(folder, spec, report, indices):
    mapping = groups(spec["shards"], SPLIT)
    batch = []
    for j in indices:
        p = folder / f"{j:03}.npz"
        part = report["parts"][j]
        if digest(p) != part["sha"]:
            raise ValueError("changed path input")
        with np.load(p, allow_pickle=False) as f:
            d = {k: f[k] for k in f.files}
        n = part["count"]
        if (
            d["x"].shape != (n, 2, STEPS, 3)
            or d["y"].shape != (n, 2)
            or any(d[k].shape != (n,) for k in ("deal", "turn", "seat", "group"))
            or not np.isin(d["y"], [0, 0.5, 1]).all()
            or not np.isin(d["seat"], [0, 1]).all()
            or any(
                mapping[s] != (j, g) for s, g in zip(d["deal"], d["group"], strict=True)
            )
            or len(set(zip(d["deal"], d["turn"]))) != n
        ):
            raise ValueError("unexpected training path identity")
        x, t = inputs(d["x"], d["end"], STEPS)
        if (t & (x[:, :, :, 0] != d["y"][:, :, None])).any():
            raise ValueError("wrong terminal outcome")
        batch.append(d)
    return {k: np.concatenate([d[k] for d in batch]) for k in batch[0]}


def summary(y, pred, ref, d):
    stats = evaluate(y, pred, ref, d["group"])
    positive = pred >= MARGIN
    stats.update(
        rescued_deals=len(np.unique(d["deal"][positive & (y == 1)])),
        harmed_deals=len(np.unique(d["deal"][positive & (y == -1)])),
    )
    return stats


def run(root, folder, out, register_only=False):
    plan = register(root, folder, out)
    if register_only:
        return
    collection = load(folder / "settings.json")
    source = load(folder / "result.json")
    if plan["paths"] != source["settings"] or len(source["parts"]) != LIMIT:
        raise ValueError("incomplete collection")
    tr = read_parts(folder, collection, source, range(SPLIT))
    target = tr["y"][:, 1] - tr["y"][:, 0]
    models = {}
    for h in DEPTHS:
        for adaptive in (False, True):
            k = f"{'adaptive' if adaptive else 'static'}-{h}"
            models[k] = fit(tr["x"], tr["end"], target, tr["group"], h, adaptive)
            print("fit", k, models[k]["penalty"], models[k]["cv_mse"], flush=True)
    manifest(
        out / "weights",
        dict(
            plan=digest(out / "settings.json"),
            data=digest(folder / "result.json"),
            models=models,
        ),
    )
    weights = load(out / "weights/settings.json")["models"]
    d = read_parts(folder, collection, source, range(SPLIT, LIMIT))
    if (
        np.intersect1d(tr["deal"], d["deal"]).size
        or np.intersect1d(tr["group"], d["group"]).size
        or len(d["deal"]) + len(tr["deal"]) != source["decisions"]
    ):
        raise ValueError("contaminated split")
    x, t = d["x"], d["end"]
    y = d["y"][:, 1] - d["y"][:, 0]
    pred = {}

    def add(name, v):
        if (
            v.shape != (len(x), 2)
            or not np.isfinite(v).all()
            or (v < 0).any()
            or (v > 1).any()
        ):
            raise ValueError("invalid score")
        pred[name] = v[:, 1] - v[:, 0]

    add("near", control(x, t, 1, "last"))
    for h in DEPTHS:
        for kind in ("last", "two", "guide", "opposed", "uniform"):
            add(f"{kind}-{h}", control(x, t, h, kind))
        for kind in ("static", "adaptive"):
            k = f"{kind}-{h}"
            add(k, score(x, t, weights[k]))
    keys = ("deal", "turn", "seat", "group", "y")
    np.savez(out / "predictions.npz", **{k: d[k] for k in keys}, **pred)
    report = dict(
        plan=digest(out / "settings.json"),
        weights=digest(out / "weights/settings.json"),
        predictions=digest(out / "predictions.npz"),
        training=len(tr["x"]),
        testing=len(x),
        deals=len(np.unique(d["deal"])),
        groups=len(np.unique(d["group"])),
        possible_rescues=int((y == 1).sum()),
        possible_harms=int((y == -1).sum()),
        comparisons={},
    )
    for h in DEPTHS:
        for label, sel in [
            ("all", np.ones(len(x), bool)),
            ("live", ~t[:, :, h - 1].any(1)),
        ]:
            panel = {k: d[k][sel] for k in keys}
            ref = pred[f"two-{h}"][sel]
            result = {}
            for k, v in pred.items():
                if k != "near" and not k.endswith("-" + str(h)):
                    continue
                s = summary(y[sel], v[sel], ref, panel)
                result[k] = s
                print(
                    h,
                    label,
                    k,
                    "n",
                    sel.sum(),
                    "mse",
                    round(s["mse"], 6),
                    "net",
                    s["net"],
                    s["net_vs_guide95"],
                    flush=True,
                )
            contrast = {
                k: summary(
                    y[sel], pred[f"adaptive-{h}"][sel], pred[f"{k}-{h}"][sel], panel
                )
                for k in ("uniform", "static")
            }
            report["comparisons"][f"{label}-{h}"] = dict(
                decisions=int(sel.sum()), versus_two=result, adaptive_versus=contrast
            )
    (out / "result.json").write_text(
        json.dumps(report, indent=2, allow_nan=False) + "\n"
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("folder", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--register-only", action="store_true")
    run(**vars(p.parse_args()))
