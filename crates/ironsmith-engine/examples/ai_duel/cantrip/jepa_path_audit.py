"""Cross-check trajectory estimates against independently encoded training games."""

import argparse
import json
from pathlib import Path
import numpy as np
import torch
from jepa_features import digest
from jepa_views import Views
from jepa_worlds import read
from jepa_path_value import score
from jepa_paths import STEPS, LIMIT, SPLIT
from jepa_contrast import groups


def load(p):
    return json.loads(p.read_text())


def reduce_logits(x):
    p = 1 / (1 + np.exp(-x.astype(float).clip(-60, 60)))
    return np.stack(
        [
            0.65 * p[..., 0:4].mean(-1) + 0.35 * p[..., 4:7].mean(-1),
            0.65 * p[..., 7:11].mean(-1) + 0.35 * p[..., 11:14].mean(-1),
            p[..., 14:18].mean(-1),
        ],
        axis=-1,
    )


def raw_check(root, j, d, encoder):
    """Decode one whole group of four deals from each shard, for all depths."""
    file_idx = 8 * j + j % 8
    path = root / "card-games-0" / f"{file_idx:04}.json.gz"
    with np.load(root / "card-data-0" / f"{j:03}.npz", allow_pickle=False) as f:
        if digest(path) != json.loads(str(f["meta"]))["hashes"][j % 8]:
            raise ValueError("different input")
    raw = []
    seats = []
    ref = []
    terminals = 0
    index = {(s, t): i for i, (s, t) in enumerate(zip(d["deal"], d["turn"]))}
    for g in read(path):
        if "winner" not in g["end"]:
            continue
        for b in g["branches"]:
            if "winner" not in b["end"]:
                continue
            key = g["seed"], b["turn"]
            pos = index[key]
            seat = b["seat"]
            if d["seat"][pos] != seat:
                raise ValueError("inconsistent seat")
            for arm, game in enumerate([g, b]):
                winner = game["end"]["winner"]
                y = 0.5 if winner is None else float(winner == seat)
                if y != d["y"][pos, arm]:
                    raise ValueError("incorrect label")
                for k in range(STEPS):
                    step = b["turn"] + 1 + k
                    row = next((r for r in game["turns"] if r["turn"] == step), None)
                    v = d["x"][pos, arm, k]
                    terminal = bool(d["end"][pos, arm, k])
                    if terminal:
                        if (
                            row is not None
                            or step <= game["end"]["turn"]
                            or (v != y).any()
                        ):
                            raise ValueError("premature outcome")
                        terminals += 1
                    else:
                        if row is None or step > game["end"]["turn"]:
                            raise ValueError("missing live boundary")
                        raw.extend(bytes.fromhex(row["x"][s]) for s in (seat, 1 - seat))
                        seats.append(seat)
                        ref.append(v)
    worst = 0.0
    for i in range(0, len(seats), 96):
        v = reduce_logits(encoder.encode(raw[2 * i : 2 * i + 192], seats[i : i + 96]))
        worst = max(worst, float(np.max(np.abs(np.array(ref[i : i + 96]) - v))))
    return len(ref), terminals, worst


def check(root, forecasts):
    torch.set_num_threads(1)
    paths = root / "paths-38"
    archive = root / "views-38"
    plan = load(paths / "settings.json")
    other = load(archive / "settings.json")
    if any(plan[k] != other[k] for k in ("models", "shards", "assets")):
        raise ValueError("different archive")
    prior = load(archive / "result.json")
    mapping = groups(plan["shards"], SPLIT)
    encoder = Views(root)
    counts = np.zeros(3, dtype=int)
    checks = []
    worst = 0.0
    for j, h in enumerate(prior["hashes"]):
        name = f"{j:03}.npz"
        p = paths / name
        if digest(archive / name) != h:
            raise ValueError("changed archived comparison")
        with np.load(p, allow_pickle=False) as f:
            d = {n: f[n] for n in f.files}
        key = {
            (int(s), int(t), int(a)): i
            for i, (s, t, a) in enumerate(zip(d["deal"], d["turn"], d["seat"]))
        }
        if len(key) != len(d["deal"]) or any(
            mapping[s] != (j, k) for s, k in zip(d["deal"], d["group"])
        ):
            raise ValueError("misaligned deal")
        pending = {
            (i, z) for i, r in enumerate(d["end"]) for z in [0, 2] if not r[:, z].any()
        }
        with np.load(archive / name, allow_pickle=False) as f:
            for s, t, a, z, y, v in zip(
                f["deal"],
                f["turn"],
                f["seat"],
                f["depth"],
                f["y"],
                reduce_logits(f["x"]),
                strict=True,
            ):
                i = key[int(s), int(t), int(a)]
                pending.remove((i, int(z) - 1))
                if (d["y"][i] != y).any():
                    raise ValueError("outcome mismatch")
                worst = max(worst, float(np.abs(d["x"][i, :, int(z) - 1] - v).max()))
                counts[0] += 1
        if pending:
            raise ValueError("missing archived forecast")
        live, end, error = raw_check(root, j, d, encoder)
        worst = max(worst, error)
        counts[1:] += (live, end)
        checks.append(digest(p))
        if j % 5 == 4:
            print(j + 1, counts, worst, flush=True)
    if not np.isfinite(worst) or worst >= 2e-6:
        raise ValueError("scores disagree")
    if checks != [x["sha"] for x in load(paths / "result.json")["parts"]]:
        raise ValueError("changed after extraction")
    check = dict(
        code=digest(__file__),
        paths=digest(paths / "result.json"),
        views=digest(archive / "result.json"),
        archived_pairs=int(counts[0]),
        raw_nonterminal=int(counts[1]),
        raw_terminal=int(counts[2]),
        max_error=worst,
    )
    print(check, flush=True)
    (paths / "audit.json").write_text(json.dumps(check, indent=2) + "\n")
    if forecasts:
        audit_fit(root)


def audit_fit(root):
    folder = root / "path-fit-38"
    paths = root / "paths-38"
    report = load(folder / "result.json")
    plan = load(folder / "settings.json")
    weights = load(folder / "weights/settings.json")
    if (
        report["plan"] != digest(folder / "settings.json")
        or weights["plan"] != report["plan"]
        or weights["data"] != digest(paths / "result.json")
        or report["predictions"] != digest(folder / "predictions.npz")
        or report["weights"] != digest(folder / "weights/settings.json")
        or any(
            digest(Path(__file__).with_name(n)) != v for n, v in plan["code"].items()
        )
    ):
        raise ValueError("changed fit")
    with np.load(folder / "predictions.npz", allow_pickle=False) as f:
        preds = {k: f[k] for k in f.files}
    offset = 0
    worst = 0.0
    for j in range(SPLIT, LIMIT):
        with np.load(paths / f"{j:03}.npz", allow_pickle=False) as f:
            n = len(f["deal"])
            section = slice(offset, offset + n)
            if any(
                not np.array_equal(f[k], preds[k][section])
                for k in ("seat", "deal", "turn", "group", "y")
            ):
                raise ValueError("changed targets")
            x, t = f["x"][:, ::-1], f["end"][:, ::-1]
            for k, m in weights["models"].items():
                v = score(x, t, m)
                worst = max(
                    worst, float(abs(preds[k][section] - (v[:, 0] - v[:, 1])).max())
                )
            for h in (3, 5):
                v = x[:, :, [0, h - 1], 0].astype(float).mean(2)
                m = t[:, :, (h - 1)].any(1)
                v[m] = x[m, :, h - 1, 0]
                worst = max(
                    worst,
                    float(abs(preds[f"two-{h}"][section] - (v[:, 0] - v[:, 1])).max()),
                )
            offset += n
    if offset != report["testing"] or worst >= 1e-10:
        raise ValueError("mismatched predictions")
    y = preds["y"][:, 1] - preds["y"][:, 0]
    for h in (3, 5):
        for k, v in report["comparisons"][f"all-{h}"]["versus_two"].items():
            selected = preds[k] >= plan["margin"]
            if (
                not np.isclose(
                    v["mse"], np.mean((y - preds[k]) ** 2), atol=1e-12, rtol=0.0
                )
                or v["rescued"] != int((y[selected] == 1).sum())
                or v["lost"] != int((y[selected] == -1).sum())
                or v["net"] != float(y[selected].sum())
            ):
                raise ValueError("mismatched scores")
    evidence = dict(
        code=digest(__file__),
        report=digest(folder / "result.json"),
        max_error=worst,
        decisions=offset,
    )
    (folder / "audit.json").write_text(json.dumps(evidence, indent=2) + "\n")
    print(evidence)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("--fit-only", action="store_true")
    a = p.parse_args()
    if a.fit_only:
        audit_fit(a.root)
    else:
        check(a.root, False)
