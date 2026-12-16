"""Paired depth contrasts, split by whether lookahead resolved either outcome."""

import argparse
import json
from pathlib import Path
import numpy as np
from jepa_features import digest
from jepa_paths import SPLIT, LIMIT
from jepa_reversal import evaluate


def read(p):
    return json.loads(p.read_text())


def summarize(root):
    out = root / "path-fit-38"
    src = root / "paths-38"
    report = read(out / "result.json")
    if read(out / "audit.json")["report"] != digest(out / "result.json") or report[
        "predictions"
    ] != digest(out / "predictions.npz"):
        raise ValueError("verify fit first")
    with np.load(out / "predictions.npz", allow_pickle=False) as f:
        p = {k: f[k] for k in f.files}
    end = []
    off = 0
    files = read(src / "result.json")["parts"]
    for j in range(SPLIT, LIMIT):
        path = src / f"{j:03}.npz"
        if digest(path) != files[j]["sha"]:
            raise ValueError("changed trajectory")
        with np.load(path, allow_pickle=False) as f:
            n = len(f["deal"])
            if any(
                not np.array_equal(f[k], p[k][off : off + n])
                for k in ("seat", "deal", "turn", "group", "y")
            ):
                raise ValueError("unaligned data")
            end.append(f["end"])
            off += n
    end = np.concatenate(end)
    early = end[:, :, 2].any(1)
    late = end[:, :, 4].any(1)
    cuts = {
        "all": np.ones(len(early), bool),
        "early": early,
        "additional": late & ~early,
        "ongoing": ~late,
    }
    if not np.all(sum(v * 1 for k, v in cuts.items() if k != "all") == 1):
        raise ValueError("overlap")
    y = p["y"][:, 1] - p["y"][:, 0]
    ref = p["two-3"]
    rows = {}
    for k, sel in cuts.items():
        rows[k] = {}
        for name in ("two-3", "last-5", "uniform-5", "static-5", "adaptive-5"):
            r = evaluate(y[sel], p[name][sel], ref[sel], p["group"][sel])
            r.update(
                n=int(sel.sum()),
                matchups=len(np.unique(p["group"][sel])),
                rescued_deals=len(
                    np.unique(p["deal"][sel & (p[name] >= 0.032) & (y == 1)])
                ),
                harmed_deals=len(
                    np.unique(p["deal"][sel & (p[name] >= 0.032) & (y == -1)])
                ),
            )
            rows[k][name] = r
            print(
                k,
                name,
                r["n"],
                r["net"],
                r["net_vs_guide"],
                r["net_vs_guide95"],
                round(r["mse_difference"], 6),
                r["difference95"],
            )
    for name, r in rows["all"].items():
        if r["net"] != sum(
            rows[k][name]["net"] for k in ("early", "additional", "ongoing")
        ):
            raise ValueError("nonadditive net")
    result = dict(
        code=digest(__file__),
        report=digest(out / "result.json"),
        description="Exploratory five-depth decision comparisons relative to two-3 at 0.032. Finish groups are retrospective diagnostics only.",
        cuts=rows,
    )
    (out / "depth.json").write_text(json.dumps(result, indent=2) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    summarize(**vars(parser.parse_args()))
