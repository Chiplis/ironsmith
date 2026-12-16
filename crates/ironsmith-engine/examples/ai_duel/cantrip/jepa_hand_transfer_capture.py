"""Preserve both sets of copy rates for exact verification after quadrature disagreement."""

from pathlib import Path
import sys, json
import numpy as np
import torch
from jepa_features import digest
from jepa_frontier import load, check
from jepa_worlds import manifest
from jepa_hand_text_live import Corrected
from jepa_hand_transfer import plan, OUT, CASES
from jepa_hand_transfer_report import measure
from jepa_hand_sampler import exact, log_specific


@torch.inference_mode()
def capture(a):
    torch.set_num_threads(1)
    base, *_ = plan(a)
    out = a / OUT
    lock = out / "freeze/settings.json"
    info = load(lock)
    path = out / "lookup.pt"
    check(
        info["weights"] == digest(path)
        and info["plan"] == digest(out / "settings.json"),
        "wrong fit",
    )
    ck = torch.load(path, map_location="cpu", weights_only=True)
    check(
        ck["plan"] == info["plan"] and len(ck["seen"]) == info["seen"], "different plan"
    )
    manifest(
        out / "check",
        dict(
            freeze=digest(lock),
            program=digest(a / "v113/jepa_hand_transfer_report.py"),
            tests=digest(a / "v113/test_jepa_hand_transfer.py"),
        ),
    )
    manifest(
        out / "capture",
        dict(
            check=digest(out / "check/settings.json"),
            program=digest(__file__),
            criterion="Retain exact scores. Recheck every log probability with an independent integral to 1e-5, recording all 40-point discrepancies.",
        ),
    )
    jobs = load(a / "boundaries/settings.json")["jobs"]
    cases = load(a / CASES)["cases"]
    models = (base, Corrected(base.net, ck["lookup"]))
    rows, problems, mult, status, coverage, novel = measure(
        a, cases, jobs, models, set(ck["seen"].tolist())
    )
    values = dict(
        rows=rows, mult=mult, formats=np.array([jobs[i]["format"] for i in rows[:, 0]])
    )
    for arm, b in zip(("history", "name"), problems, strict=True):
        chosen, remaining = map(np.array, zip(*b))
        values[arm] = chosen
        values[arm + "_remaining"] = remaining
    p = out / "rates.npz"
    np.savez_compressed(p, **values)
    manifest(
        out / "captured",
        dict(
            settings=digest(out / "capture/settings.json"),
            rates=digest(p),
            status=status,
            coverage=coverage,
            novel=novel,
        ),
    )
    for arm in ("history", "name"):
        chosen, remaining = values[arm], values[arm + "_remaining"]
        ll = np.log(exact(chosen, remaining))
        err = abs(
            ll
            - log_specific(
                torch.from_numpy(chosen), torch.from_numpy(remaining)
            ).numpy()
        )
        print(
            arm,
            "invalid",
            int((~np.isfinite(ll)).sum()),
            "max log",
            max(ll + mult),
            "maximum quadrature error",
            err.max(),
            "disagreements",
            sum(err >= 1e-5),
            "maximum ratio",
            (chosen / remaining[:, None]).max(),
        )


if __name__ == "__main__":
    capture(Path(sys.argv[1]))
