"""Verify the model, net rescue accounting, and sensitivity to a shared prompt cap."""

import json, sys
from pathlib import Path
import numpy as np
from jepa_extension_fit import collect
from jepa_extension import evaluate, MARGIN
from jepa_frontier import load, check, digest
from jepa_path_value import score, control
from jepa_reversal import evaluate as compare
from jepa_long_paths import SPLIT, LIMIT


def estimates(data, model, reference, cap):
    x, t, c = data["x"], data["end"], data["cost"]
    h, v = evaluate(x, t, model)
    ref = score(x, t, reference)
    # Stop at the last common boundary strictly before either line exceeds the cap.
    ok = (c.cumsum(2).max(1) <= cap).sum(1)
    lengths = np.minimum(h, ok)
    baseline = np.minimum(5, ok)

    def truncate(values, selected, actual, adaptive):
        out = values.copy()
        for k in range(9):
            ids = (actual == k) & (actual < selected)
            if not ids.any():
                continue
            if k == 0:
                out[ids] = 0.5
            elif adaptive and k >= 3:
                out[ids] = score(x[ids], t[ids], model["short"])
            else:
                out[ids] = control(x[ids], t[ids], min(k, 3), "two")
        return out[:, 1] - out[:, 0]

    return (
        truncate(v, h, lengths, True),
        truncate(ref, 5, baseline, False),
        int((h > lengths).sum()),
        int((5 > baseline).sum()),
    )


def run(a):
    folder = a / "extension"
    result = load(folder / "result.json")
    for k, p in (
        ("plan", "settings.json"),
        ("weights", "weights/settings.json"),
        ("predictions", "scores.npz"),
    ):
        check(result[k] == digest(folder / p), "wrong fit")
    spec = load(folder / "settings.json")
    for name, h in spec["code"].items():
        check(digest(Path(__file__).with_name(name)) == h, "wrong source")
    check(
        spec["control"] == digest(a / "path-fit-38/weights/settings.json")
        and result["source"] == digest(a / "long-paths/result.json"),
        "wrong data",
    )
    old = load(a / "path-fit-38/weights/settings.json")["models"]["static-5"]
    policy = load(folder / "weights/settings.json")["model"]
    d = collect(a, load(a / "long-paths/result.json"), range(SPLIT, LIMIT))
    y = d["y"][:, 1] - d["y"][:, 0]
    with np.load(folder / "scores.npz", allow_pickle=False) as f:
        h, v = evaluate(d["x"], d["end"], policy)
        check(
            np.array_equal(h, f["horizon"])
            and np.allclose(v[:, 1] - v[:, 0], f["selective"], rtol=0, atol=1e-10),
            "changed scores",
        )
        for i in range(len(y)):
            n = int(h[i])
            ends = d["end"][i, :, :n]
            expected = [
                int(2 + (~ends[:, :-1]).sum()),
                int(d["cost"][i, :, :n].sum()),
                int(d["cost"][i, :, :n].sum(1).max() > 160),
            ]
            check(np.array_equal(f["selective_work"][i], expected), "bad cost")
            if n == 1:
                check(
                    np.ptp(d["x"][i, :, 0, :], axis=0).max() <= 1e-6 and not ends.any(),
                    "unexpected cutoff",
                )
        with np.load(a / "path-fit-38/predictions.npz", allow_pickle=False) as base:
            check(
                np.allclose(f["fixed-5"], base["static-5"], rtol=0, atol=1e-6)
                and np.array_equal(f["fixed-5"] >= MARGIN, base["static-5"] >= MARGIN),
                "control mismatch",
            )
        available = d["x"][:, 1, 2] - d["x"][:, 0, 2]
        check(np.isfinite(available).all(), "missing prefix")
    analysis = {}
    for cap in [80, 120, 160, 100000]:
        p, r, na, nb = estimates(d, policy, old, cap)
        stats = compare(y, p, r, d["group"])
        delta = (p >= MARGIN).astype(int) - (r >= MARGIN).astype(int)
        change = delta * y
        check(stats["net_vs_guide"] == float(change.sum()), "different net")
        # A matched estimate of additional rescues on decisions still in progress.
        ongoing = ~d["end"][:, :, 8].any(1)
        analysis[cap] = dict(
            selective_truncated=na,
            five_truncated=nb,
            selective_net=stats["net"],
            five_net=float(y[r >= MARGIN].sum()),
            gains=int((change == 1).sum()),
            losses=int((change == -1).sum()),
            net=stats["net_vs_guide"],
            net95=stats["net_vs_guide95"],
            ongoing_net=float(change[ongoing].sum()),
            already_ended_net=float(change[~ongoing].sum()),
        )
        print(cap, analysis[cap], flush=True)
    check(
        analysis[100000]["net"] == result["methods"]["selective"]["net_vs_five"]
        and not analysis[100000]["selective_truncated"],
        "different uncapped score",
    )
    output = dict(
        report=digest(folder / "result.json"),
        program=digest(Path(__file__)),
        caps=analysis,
    )
    (folder / "audit.json").write_text(json.dumps(output, indent=2) + "\n")


if __name__ == "__main__":
    run(Path(sys.argv[1]))
