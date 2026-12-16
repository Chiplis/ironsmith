"""Fit a three-turn policy to paired intervention returns, calibrating by decision type."""

from pathlib import Path
import argparse
import json
from collections import Counter
import numpy as np
import torch
from train_academy import pack, train


def read(files):
    seen = set()
    rows = []
    branches = 0
    for f in files:
        for line in f.read_text().splitlines():
            row = json.loads(line)
            seed, k = row["seed"], row["kind"]
            if seed in seen or k != seed % 3 or row["seat"] != int(k > 0):
                raise ValueError("duplicate or misaligned horizon deal")
            seen.add(seed)
            branches += 1
            if bool(row["menus"]) != row["choice"] or len(row["menus"]) > 1:
                raise ValueError("missing or repeated probe")
            for m in row["menus"]:
                x = np.asarray(m["x"])
                q = np.asarray(m["q"])
                if (
                    x.shape != (len(q), 32)
                    or not 2 <= len(q) <= 8
                    or not np.isfinite(x).all()
                    or not np.isfinite(q).all()
                    or not (x[:, :3] == np.eye(3)[k]).all()
                    or not 0 <= m["pick"] < len(q)
                    or q[m["pick"]] != row["score"]
                ):
                    raise ValueError("invalid alternative or score")
                branches += len(q) - 1
                if q.max() != q.min():
                    rows.append((seed, k, m))
    return rows, dict(deals=len(seen), rollouts=branches)


@torch.no_grad()
def calibrate(model, rows):
    x, q = pack(rows)
    i = torch.arange(len(rows))
    base = torch.tensor([r[2]["pick"] for r in rows])
    before = q[i, base]
    scores = model(x)[0].masked_fill(~q.isfinite(), -torch.inf)
    grid = []
    for margin in [0.25, 0.5, 0.75, 1.0, 1.5, 2.0, 3.0, 5.0, 10.0]:
        z = scores.clone()
        z[i, base] += margin
        pick = z.argmax(1)
        delta = q[i, pick] - before
        # Do not trade away known wins for a better material estimate.
        lost = ((before == 100) & (delta < 0)).sum().item()
        result = dict(
            margin=margin,
            gain=delta.sum().item(),
            changes=(pick != base).sum().item(),
            lost=lost,
        )
        grid.append(result)
    return max(grid, key=lambda x: (-x["lost"], x["gain"], x["margin"]))


def fit(base, out, files, protect=False):
    torch.set_num_threads(1)
    rows, report = read(files)
    # Keep the three task types balanced in the calibration fold.
    fit = [r for r in rows if (r[0] // 3) % 6]
    dev = [r for r in rows if not (r[0] // 3) % 6]
    if min(Counter(k for _, k, _ in fit).get(k, 0) for k in range(3)) < 32:
        raise ValueError("too few training deals")
    h = {}
    cuts = []
    for k, name in enumerate(("resource", "defense", "target")):
        subset = [r for r in fit if r[1] == k]
        valid = [r for r in dev if r[1] == k]
        if not valid:
            raise ValueError("missing calibration deals")
        net, head = train(subset, 121, {})
        cuts.append(dict(task=name, n=len(valid), **calibrate(net, valid)))
        del head["stage"], head["margin"]
        head["schema"] = "ironsmith-horizon-v1"
        h[name] = head
    report.update(train=len(fit), calibration=len(dev), tasks=cuts)
    h["margins"] = [c["margin"] for c in cuts]
    data = json.loads(base.read_text())
    if "horizon" in data or data["academy"]["stage"] != 120:
        raise ValueError("expected v120")
    if protect:
        h["protect"] = "race-v1"
    data["horizon"] = h
    out.write_text(json.dumps(data, separators=(",", ":"), allow_nan=False))
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("base", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("lessons", nargs="+", type=Path)
    p.add_argument(
        "--protect",
        action="store_true",
        help="keep the tactical specialist near lethal (v121b)",
    )
    args = p.parse_args()
    fit(args.base, args.out, args.lessons, args.protect)
