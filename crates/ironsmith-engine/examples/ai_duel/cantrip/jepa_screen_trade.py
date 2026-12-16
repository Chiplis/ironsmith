"""Exploratory reallocation on recorded training decisions. Each alternative has its own sample."""

from pathlib import Path
import json, sys
import numpy as np
from jepa_features import digest
from jepa_screen_study import additional


def load(f):
    return json.loads(f.read_text())


def compare(root):
    d = root / "screen-38"
    a = root / "screen-audit"
    fit = root / "path-fit-38"
    data = root / "paths-38"
    refs = load(a / "result.json")
    parts = load(data / "result.json")
    s = load(d / "settings.json")
    report = load(d / "result.json")
    if not all(
        digest(file) == h
        for file, h in (
            (d / "gates.npz", report["predictions"]),
            (fit / "predictions.npz", s["forecasts"]),
            (a / "menus.npz", refs["menus"]),
            (d / "result.json", load(a / "settings.json")["report"]),
            (data / "result.json", s["data"]),
        )
    ):
        raise ValueError("changed inputs")
    types = np.load(a / "menus.npz")["kind"]
    go = np.load(d / "gates.npz")["tied"]
    p = np.load(fit / "predictions.npz")
    dy = p["y"][:, 1] - p["y"][:, 0]
    main = types == "resources"
    extra = np.isin(types, ["land", "pass", "cast"])
    far = p["static-5"] >= 0.032
    near = p["near"] >= 0.032
    chunks = []
    for j in range(24, 38):
        path = data / f"{j:03}.npz"
        if digest(path) != parts["parts"][j]["sha"]:
            raise ValueError("bad shard")
        with np.load(path) as f:
            chunks.append(additional(f["end"]))
    cost = np.concatenate(chunks)
    base = main & far
    ref = main * (cost + 2)
    labels, idx = np.unique(p["group"], return_inverse=True)
    g = len(labels)
    samples = np.random.default_rng(6101).multinomial(g, np.ones(g) / g, size=5000)

    def draws(v):
        return samples @ np.bincount(
            idx.reshape(-1), weights=v.astype(float), minlength=g
        )

    def stats(use, work):
        delta = dy * (use.astype(float) - base)
        r = np.flatnonzero(use & (dy == 1))
        h = np.flatnonzero(use & (dy == -1))
        return dict(
            boundaries=int(work.sum()),
            saved=float(1 - work.sum() / ref.sum()),
            saved95=np.quantile(1 - draws(work) / draws(ref), [0.025, 0.975]).tolist(),
            recommended=int(use.sum()),
            rescues=len(r),
            harmed=len(h),
            rescued_deals=len(np.unique(p["deal"][r])),
            harmed_deals=len(np.unique(p["deal"][h])),
            net=int(dy[use].sum()),
            change=float(delta.sum()),
            change95=np.quantile(draws(delta), [0.025, 0.975]).tolist(),
        )

    out = dict(
        control=stats(base, ref),
        early=stats(main & near, main * 2),
        expanded=stats(
            (main & go & far) | (extra & near), main * (2 + go * cost) + 2 * extra
        ),
        full=stats((main | extra) & far, (main | extra) * (cost + 2)),
    )
    result = dict(
        program=digest(__file__),
        audit=digest(a / "result.json"),
        forecasts=s["forecasts"],
        rows=len(types),
        groups=g,
        description="Exploratory comparison on single realized training pairs. Each action pair pays for its own first turn. Actual search can share teacher continuations but must verify a change on two samples.",
        scenarios=out,
    )
    (a / "trade.json").write_text(json.dumps(result, indent=2) + "\n")
    for k, v in out.items():
        print(k, v)


if __name__ == "__main__":
    compare(Path(sys.argv[1]))
