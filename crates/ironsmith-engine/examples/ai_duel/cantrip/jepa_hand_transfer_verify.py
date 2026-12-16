"""Independently integrate the race probability over short intervals, retaining the original tolerance."""

from pathlib import Path
import json, sys
import numpy as np
import torch
from jepa_features import digest
from jepa_frontier import load, check
from jepa_worlds import manifest
from jepa_hand_fit import interval
from jepa_hand_sampler import exact, log_specific
from jepa_hand_transfer import OUT


def integrate(selected, other):
    """Clock of first excluded copy in units of total excluded rate.

    When the unchosen pool is very small, even a single selected rate
    can be much larger than that pool's entire rate. Resolve the rapidly
    changing integrand near zero rather than relying on a single grid.
    """
    check(
        selected.ndim == 2
        and other.shape == (len(selected),)
        and np.isfinite(selected).all()
        and np.isfinite(other).all()
        and (selected >= 0).all()
        and (other > 0).all()
        and (selected.max(1) > 0).all(),
        "invalid rates",
    )
    ratio = selected / other[:, None]
    check(ratio.max() <= 401, "unsupported rates")
    x, w = np.polynomial.legendre.leggauss(20)
    edges = [0.0, *(2.0**i for i in range(-10, 9))]
    ans = np.zeros(len(other))
    for left, right in zip(edges, edges[1:]):
        t = left + (right - left) * (x + 1) / 2
        mass = w * (right - left) * np.exp(-t) / 2
        value = -np.expm1(-ratio[:, :, None] * t)
        value[ratio == 0] = 1.0
        ans += value.prod(1) @ mass
    return np.log(ans)


def verify(data, arm):
    chosen, remaining = data[arm], data[arm + "_remaining"]
    ll = np.log(exact(chosen, remaining))
    other = integrate(chosen, remaining)
    err = float(abs(ll - other).max())
    check(
        np.isfinite(ll).all() and max(ll + data["mult"]) < 1e-6 and err < 1e-5,
        "inconsistent probability",
    )
    old = log_specific(torch.from_numpy(chosen), torch.from_numpy(remaining)).numpy()
    delta = abs(ll - old)
    bad = np.where(delta >= 1e-5)[0]
    check(np.isfinite(delta).all(), "invalid original quadrature")
    return (
        ll + data["mult"],
        err,
        dict(
            count=len(bad),
            maximum=float(delta.max()),
            failed_rows=bad.tolist(),
            ratios=(chosen[bad].max(1) / remaining[bad]).tolist(),
        ),
    )


def evaluate(a):
    torch.set_num_threads(1)
    out = a / OUT
    meta = load(out / "captured/settings.json")
    check(
        meta["rates"] == digest(out / "rates.npz")
        and meta["settings"] == digest(out / "capture/settings.json"),
        "rate archive changed",
    )
    lock = out / "verify"
    manifest(
        lock,
        dict(
            captured=digest(out / "captured/settings.json"),
            program=digest(__file__),
            tests=digest(Path(__file__).with_name("test_jepa_hand_transfer_verify.py")),
        ),
    )
    data = dict(np.load(out / "rates.npz"))
    rows = data["rows"]
    check(
        len(set(map(tuple, rows[:, :4]))) == len(rows)
        and (rows[:, 0] >= 192).all()
        and (rows[:, 0] < 304).all(),
        "duplicate or other matchup",
    )
    hist, eh, oh = verify(data, "history")
    name, en, on = verify(data, "name")
    z = np.load(a / "hand-text/scores.npz")
    first = interval(z["name"] - z["history"], z["groups"])
    fmt = data["formats"]

    def summarize(mask):
        if not mask.any():
            return dict(hands=0)
        return dict(
            hands=int(mask.sum()),
            deals=len(set(rows[mask, 1])),
            history=float(hist[mask].mean()),
            name=float(name[mask].mean()),
            gain=interval((name - hist)[mask], rows[mask, 0]),
        )

    report = dict(
        settings=digest(out / "check/settings.json"),
        verification=digest(lock / "settings.json"),
        status=meta["status"],
        coverage=meta["coverage"],
        novel=meta["novel"],
        errors=[eh, en],
        original_quadrature=dict(history=oh, name=on),
        original_posthoc=first,
        all=summarize(rows[:, 0] >= 0),
        queried=summarize(rows[:, 4] == 1),
        unseen=summarize(rows[:, 5] > 0),
        formats={f: summarize(fmt == f) for f in sorted(set(fmt))},
    )
    check(
        len(rows) == report["status"]["scored"]
        and report["queried"]["hands"] == report["coverage"]["scored"],
        "lost scores",
    )
    scores = out / "scores.npz"
    np.savez_compressed(scores, rows=rows, history=hist, name=name, formats=fmt)
    report["scores"] = digest(scores)
    (out / "result.json").write_text(json.dumps(report, indent=2) + "\n")
    print(
        {k: v for k, v in report.items() if k not in ("formats", "original_quadrature")}
    )


if __name__ == "__main__":
    evaluate(Path(sys.argv[1]))
