"""Time allocation study on archived v115 interventions. No live game outcomes are inputs."""

import argparse
import json
from pathlib import Path
import numpy as np
from jepa_features import digest
from jepa_worlds import manifest
from jepa_path_fit import read_parts
from jepa_path_value import score
from jepa_path_screen import FLOOR, calibrate, continue_menu

READ = Path(__file__).resolve().parent
MODES = ("always", "tied", "learned", "guide")
MARGIN = 0.032


def load(p):
    return json.loads(p.read_text())


def plan(root, out):
    folder = root / "paths-38"
    fit = root / "path-fit-38"
    dataset = load(folder / "result.json")
    weights = load(fit / "weights/settings.json")
    report = load(fit / "result.json")
    if (
        dataset["settings"] != digest(folder / "settings.json")
        or len(dataset["parts"]) != 38
        or load(folder / "audit.json")["paths"] != weights["data"]
        or weights["data"] != digest(folder / "result.json")
        or report["weights"] != digest(fit / "weights/settings.json")
        or load(fit / "audit.json")["report"] != digest(fit / "result.json")
        or report["predictions"] != digest(fit / "predictions.npz")
        or load(fit / "settings.json")["code"]["jepa_path_value.py"]
        != digest(READ / "jepa_path_value.py")
    ):
        raise ValueError("changed path archive")
    cfg = dict(
        data=weights["data"],
        forecasts=report["predictions"],
        scorer=report["weights"],
        modes=list(MODES),
        split=24,
        margin=MARGIN,
        first=FLOOR,
        primary="Among first-draw five-turn pairs reaching 0.016, retain at least 95 percent. Measure simulated turn boundaries saved. Terminals at boundary one always continue.",
        comparison="Learned screen versus equal scores across all three evaluators. Report recommendations, rescues and harms on single recorded continuations at 0.032. No full-game claims.",
        fit="Train a logistic classifier on the first-turn values with the static-5 score as the target. Set the cutoff for 95 percent sensitivity on every fourth sorted fitting matchup. Both steps use only the first 24 shards.",
        uncertainty="5000 paired resamples of whole unordered check matchups. A boundary costs one per still active branch at the start of its turn, including a turn in which it finishes.",
        code={
            n: digest(READ / n)
            for n in (
                "jepa_path_screen.py",
                "jepa_screen_study.py",
                "jepa_path_fit.py",
                "jepa_path_value.py",
                "jepa_contrast.py",
                "jepa_reversal.py",
            )
        },
    )
    manifest(out, cfg)
    return dataset, weights["models"]["static-5"]


def additional(t):
    if (
        t.ndim != 3
        or t.shape[1:] != (2, 5)
        or t.dtype != bool
        or (t[:, :, :-1] & ~t[:, :, 1:]).any()
    ):
        raise ValueError("invalid termination flags")
    return (~t[:, :, :-1]).sum((1, 2))


def report(d, deep, flags):
    eligible = deep >= FLOOR
    recommended = deep >= MARGIN
    y = d["y"][:, 1] - d["y"][:, 0]
    bonus = additional(d["end"])
    groups, idx = np.unique(d["group"], return_inverse=True)
    idx = idx.reshape(-1)
    g = len(groups)
    draws = np.random.default_rng(6015).multinomial(g, np.ones(g) / g, size=5000)

    def sums(x):
        return draws @ np.bincount(idx, weights=np.asarray(x, dtype=float), minlength=g)

    def ci(x):
        return np.quantile(x, [0.025, 0.975]).tolist()

    def ratio(a, b):
        x, y = sums(a), sums(b)
        if np.min(y) <= 0:
            raise ValueError("unidentified ratio")
        return dict(mean=float(np.sum(a) / np.sum(b)), interval95=ci(x / y))

    def paired(x):
        return dict(total=float(np.sum(x)), interval95=ci(sums(x)))

    runs = {}
    for k, hold in flags.items():
        use = hold & recommended
        net = y * use
        runs[k] = dict(
            stopped=int((~hold).sum()),
            continued=int(hold.sum()),
            kept=int((hold & eligible).sum()),
            recall=ratio(hold & eligible, eligible),
            saved=ratio(bonus * (~hold), 2 + bonus),
            boundaries=int((2 + bonus * hold).sum()),
            recommended=int(use.sum()),
            rescued=int((net == 1).sum()),
            harmed=int((net == -1).sum()),
            rescued_deals=int(len(np.unique(d["deal"][net == 1]))),
            net=float(net.sum()),
            net_vs_full=paired(net - y * recommended),
            net_vs_tied=paired(net - y * (recommended & flags["tied"])),
            saved_vs_tied=ratio(
                bonus * (flags["tied"].astype(float) - hold), 2 + bonus
            ),
        )
    return dict(
        n=len(y),
        deals=len(np.unique(d["deal"])),
        groups=g,
        eligible=int(eligible.sum()),
        runs=runs,
    )


def run(root, out, register_only=False):
    parts, weights = plan(root, out)
    if register_only:
        return
    folder = root / "paths-38"
    cfg = load(folder / "settings.json")
    tr = read_parts(folder, cfg, parts, range(24))

    def reference(u):
        return np.diff(score(u["x"], u["end"], weights), axis=1)[:, 0]

    model = calibrate(tr["x"], tr["end"], tr["group"], reference(tr))
    manifest(out / "weights", dict(plan=digest(out / "settings.json"), model=model))
    print(
        "cutoff",
        model["threshold"],
        "calibration",
        model["kept"],
        model["positives"],
        flush=True,
    )
    d = read_parts(folder, cfg, parts, range(24, 38))
    if any(np.intersect1d(tr[k], d[k]).size for k in ("group", "deal")):
        raise ValueError("leakage across groups")
    # Construct the gates before computing any check target.
    flags = {
        k: continue_menu(d["x"][:, :, :1], d["end"][:, :, :1], k, model) for k in MODES
    }
    deep = reference(d)
    with np.load(root / "path-fit-38/predictions.npz", allow_pickle=False) as f:
        if not np.array_equal(deep, f["static-5"]) or any(
            not np.array_equal(d[k], f[k])
            for k in ("group", "deal", "seat", "turn", "y")
        ):
            raise ValueError("different frozen predictions")
    summary = report(d, deep, flags)
    np.savez(out / "gates.npz", **flags)
    summary.update(
        plan=digest(out / "settings.json"),
        weights=digest(out / "weights/settings.json"),
        predictions=digest(out / "gates.npz"),
    )
    (out / "result.json").write_text(json.dumps(summary, indent=2) + "\n")
    for k, s in summary["runs"].items():
        print(
            k,
            s["kept"],
            summary["eligible"],
            s["recall"],
            s["saved"],
            s["rescued"],
            s["harmed"],
            s["net_vs_full"],
            flush=True,
        )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--register-only", action="store_true")
    run(**vars(p.parse_args()))
