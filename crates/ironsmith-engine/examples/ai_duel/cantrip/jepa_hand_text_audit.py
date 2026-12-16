"""Rebuild unseen-card questions, integrate full-hand probabilities and replay viewer-only rates."""

from pathlib import Path
import math, sys, json
import numpy as np
import torch
from jepa_features import digest
from jepa_frontier import check, load
from jepa_hand_text import ARMS, basis, frozen, register, SEED
from jepa_hand_text_live import Corrected
from jepa_hand_audit import labels
from jepa_boundaries import schedule


def conceal(meta, names, copies, h, seen, pred):
    groups = pred["task"]
    offsets = np.bincount(groups).cumsum()
    rng = np.random.default_rng(SEED + 1)
    pos = task = 0
    unseen = ~np.isin(names, seen)
    for i, size in enumerate(meta[:, 6]):
        ids = np.arange(pos, pos + size)
        pos += size
        slots = np.repeat(ids, h[ids])
        options = slots[unseen[slots]]
        if not len(options):
            continue
        target = rng.choice(options)
        rest = list(slots)
        rest.remove(target)
        choices = [j for j in ids if unseen[j] and copies[j] > rest.count(j)]
        if len(choices) < 2:
            continue
        check(
            pred["rows"][task] == i
            and pred["candidate"][pred["target"][task]] == target,
            "wrong target",
        )
        check(
            np.array_equal(pred["rest"][task][pred["rest"][task] != 0] - 1, rest),
            "observed remainder",
        )
        start = offsets[task - 1] if task else 0
        subset = slice(start, offsets[task])
        check(
            np.all(groups[subset] == task)
            and np.array_equal(pred["candidate"][subset], choices)
            and start <= pred["target"][task] < offsets[task],
            "invalid candidates",
        )
        check(
            np.array_equal(
                pred["available"][subset], [copies[j] - rest.count(j) for j in choices]
            ),
            "wrong multiplicity",
        )
        task += 1
    check(task == len(pred["rows"]), "missing questions")


def integrate(z, other):
    # Independent 96-point integration over the earliest clock outside the hidden set.
    nodes, mass = np.polynomial.laguerre.laggauss(96)
    prob = np.zeros(len(other))
    used = z > 0
    relative = (z / other[:, None])[used]
    rows = np.repeat(np.arange(len(other)), used.sum(1))
    for t, p in zip(nodes, mass, strict=True):
        prob += p * np.exp(
            np.bincount(
                rows, weights=np.log(-np.expm1(-t * relative)), minlength=len(other)
            )
        )
    return prob


def check_scores(arm, pred, copies, h, g):
    rates = pred[arm + "_rates"].astype(float)
    group_sizes = np.bincount(g, weights=h).astype(int)
    selected = np.zeros((len(group_sizes), 9))
    row = np.repeat(g, h)
    col = np.arange(len(row)) - np.repeat(
        group_sizes.cumsum() - group_sizes, group_sizes
    )
    selected[row, col] = np.repeat(rates, h)
    total = np.bincount(g, weights=copies * rates)
    multi = np.bincount(
        g, weights=[math.log(math.comb(n, r)) for n, r in zip(copies, h, strict=True)]
    )
    value = integrate(selected, total - selected.sum(1))
    dh = float(abs(np.log(value) + multi - pred[arm]).max())
    # Reinsert each possible missing copy and use the exact conditional multiplicity.
    subset = pred["task"]
    choices = pred["candidate"]
    rest = np.r_[0.0, rates][pred["rest"]][subset]
    taken = np.column_stack([rest, rates[choices]])
    other = total[pred["rows"][subset]] - taken.sum(1)
    base = integrate(taken, other) * pred["available"]
    p = base / np.bincount(subset, weights=base)[subset]
    dc = float(abs(p - pred[arm + "_prob"]).max())
    check(
        dh < 1e-5
        and dc < 1e-6
        and abs(np.log(p[pred["target"]]) - pred[arm + "_hidden"]).max() < 1e-5,
        "score disagreement",
    )
    return dict(hand=dh, probability=dc)


@torch.inference_mode()
def audit(a):
    torch.set_num_threads(1)
    out, _, table = register(a)
    result = load(out / "result.json")
    lock = load(out / "freeze/settings.json")
    check(
        digest(out / "check/settings.json") == result["settings"]
        and digest(out / "scores.npz") == result["evidence"]
        and digest(out / "models.pt") == lock["models"],
        "stale report",
    )
    ck = torch.load(out / "models.pt", weights_only=True, map_location="cpu")
    z = np.load(a / "hand-data/data.npz")
    pred = dict(np.load(out / "scores.npz"))
    meta = z["meta"][pred["ids"]]
    old = np.load(a / "hand-study/scores.npz")
    check(
        np.array_equal(meta, old["meta"])
        and np.array_equal(pred["groups"], old["groups"])
        and np.array_equal(pred["formats"], old["formats"]),
        "panel mismatch",
    )
    k = meta[:, 6]
    idx = np.arange(k.sum()) + np.repeat(meta[:, 5] - k.cumsum() + k, k)
    names = z["names"][idx]
    copies = z["copies"][idx].astype(int)
    h = z["hidden"][idx].astype(int)
    g = np.repeat(np.arange(len(meta)), k)
    check(
        np.array_equal(names, pred["names"])
        and np.array_equal(pred["seen"], ck["seen"].numpy()),
        "vocabulary mismatch",
    )
    conceal(meta, names, copies, h, pred["seen"], pred)
    model = Corrected(frozen(a), basis(table, "text") @ ck["weights"]["text"])
    report = labels(a, meta, z, schedule(4), model, pred["text_rates"])
    report.update(
        program=digest(__file__),
        live=digest(Path(__file__).with_name("jepa_hand_text_live.py")),
        base=digest(a / "hand-audit-code/jepa_hand_audit.py"),
        source=digest(out / "result.json"),
        problems=len(pred["rows"]),
        errors={},
    )
    for arm in ("history", *ARMS):
        report["errors"][arm] = check_scores(arm, pred, copies, h, g)
        check(
            abs(pred[arm].mean() - result["scores"][arm]) < 1e-12
            and abs(pred[arm + "_hidden"].mean() - result["held_name"]["scores"][arm])
            < 1e-12,
            "wrong summary",
        )
    for key, sel, info in [
        ("", slice(None), result),
        ("_hidden", pred["rows"], result["held_name"]),
    ]:
        diff = pred["text" + key] - pred["shuffled" + key]
        groups = pred["groups"][sel]
        records = np.asarray(
            [[diff[groups == k].sum(), (groups == k).sum()] for k in np.unique(groups)]
        )
        rng = np.random.default_rng(260412)
        sim = records[rng.choice(len(records), (12000, len(records)))].sum(1)
        boot = sim[:, 0] / sim[:, 1]
        comp = info["differences"]["text_vs_shuffled"]
        check(
            abs(comp["mean"] - diff.mean()) < 1e-12
            and np.allclose(
                np.percentile(boot, [2.5, 97.5]), comp["interval95"], rtol=0, atol=1e-12
            ),
            "incorrect interval",
        )
    (out / "audit.json").write_text(
        json.dumps(report, indent=2, allow_nan=False) + "\n"
    )
    print(report, flush=True)


if __name__ == "__main__":
    audit(Path(sys.argv[1]))
