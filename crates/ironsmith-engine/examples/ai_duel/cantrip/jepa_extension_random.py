"""Compare learned allocation with the expected result of randomly extending searches."""

import sys, json
from pathlib import Path
import numpy as np
from jepa_frontier import check, load, digest
from jepa_extension_fit import collect
from jepa_extension_audit import estimates
from jepa_extension import work, MARGIN
from jepa_long_paths import SPLIT, LIMIT
from jepa_path_screen import continue_menu
from jepa_path_value import score, control


def bootstrap(group, diff):
    ids = np.unique(group, return_inverse=True)[1].reshape(-1)
    totals = np.bincount(ids, weights=diff)
    draws = np.random.default_rng(9221).integers(len(totals), size=(5000, len(totals)))
    return np.quantile(totals[draws].sum(1), [0.025, 0.975]).tolist()


def match_cost(cheap, all_long, used):
    """One label-free extension probability, constrained by both resource totals."""
    a, b, w = [v[:, :2].sum(0) for v in (cheap, all_long, used)]
    if not (np.all(b > a) and np.all(a <= w) and np.all(w <= b)):
        raise ValueError("nonmonotone costs")
    return float(np.min((w - a) / (b - a)))


def compare(d, plan, ref, selected_depth):
    x, t, c = d["x"], d["end"], d["cost"]
    active = continue_menu(x, t, "tied")
    eligible = active & ~t[:, :, 2].all(1)
    short = np.where(active, 3, 1)
    deep = np.where(eligible, 9, short)
    check(
        np.isin(selected_depth, [1, 3, 9]).all()
        and np.all(short <= selected_depth)
        and np.all(selected_depth <= deep),
        "ineligible extension",
    )
    costs = [work(t, c, h) for h in (short, deep, selected_depth)]
    p_cost = match_cost(*costs)
    p_count = float((selected_depth == 9).sum() / eligible.sum())
    s, l, m = [v[:, :2].sum(0) for v in costs]
    y = d["y"][:, 1] - d["y"][:, 0]
    stats = {}
    for cap in (160, 100000):
        predictions, _, _, _ = estimates(d, plan, ref, cap)
        selected = y * (predictions >= MARGIN)
        first = score(x, t, plan["short"])
        last = score(x, t, plan["long"])
        allowed = (c.cumsum(2).max(1) <= cap).sum(1)
        for j in range(3):
            k = allowed == j
            if k.any():
                first[k] = 0.5 if not j else control(x[k], t[k], j, "two")
        last[allowed < 9] = first[allowed < 9]
        short_gain = y * active * (first[:, 1] - first[:, 0] >= MARGIN)
        long_gain = np.where(
            eligible, y * (last[:, 1] - last[:, 0] >= MARGIN), short_gain
        )
        check(
            np.array_equal(
                selected, np.where(selected_depth == 9, long_gain, short_gain)
            ),
            "counterfactual mismatch",
        )
        for name, p in (("count", p_count), ("cost", p_cost)):
            lottery = short_gain + p * (long_gain - short_gain)
            diff = selected - lottery
            stats[f"{name}-{cap}"] = dict(
                extension_probability=p,
                random_work=(s + p * (l - s)).tolist(),
                random_net=float(lottery.sum()),
                selective_net=float(selected.sum()),
                difference=float(diff.sum()),
                difference95=bootstrap(d["group"], diff),
            )
    return dict(
        eligible=int(eligible.sum()),
        extended=int((selected_depth == 9).sum()),
        selective_work=m.tolist(),
        comparisons=stats,
    )


def run(a):
    folder = a / "extension"
    record = load(folder / "result.json")
    check(
        digest(folder / "scores.npz") == record["predictions"]
        and digest(folder / "weights/settings.json") == record["weights"]
        and digest(a / "long-paths/result.json") == record["source"],
        "changed files",
    )
    d = collect(a, load(a / "long-paths/result.json"), range(SPLIT, LIMIT))
    plan = load(folder / "weights/settings.json")["model"]
    ref = load(a / "path-fit-38/weights/settings.json")["models"]["static-5"]
    with np.load(folder / "scores.npz", allow_pickle=False) as f:
        result = compare(d, plan, ref, f["horizon"])
    report = dict(
        program=digest(Path(__file__)),
        cap_code=digest(Path(__file__).with_name("jepa_extension_audit.py")),
        source=digest(folder / "result.json"),
        design="Exploratory. Hold one-turn tie rule fixed. Expected result over random subsets with matching extension count or both work totals in expectation. Work match uses uncapped demand. Paired matchup bootstrap holds probability fixed.",
        **result,
    )
    (folder / "allocation.json").write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(result))


if __name__ == "__main__":
    run(Path(sys.argv[1]))
