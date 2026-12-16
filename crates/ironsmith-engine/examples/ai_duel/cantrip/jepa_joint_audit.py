"""Reconstruct held-out action scores from frozen joint models and earlier views."""

import argparse
import json
from pathlib import Path

import numpy as np
import torch

from jepa_contrast import groups
from jepa_features import digest
from jepa_joint_outcomes import Joint, Guide
from jepa_siblings import LIMIT, SPLIT


def read(path):
    return json.loads(path.read_text())


def checkpoints(root, folder, plan, report, width):
    expected = read(folder / "weights/settings.json")
    if report["weights"] != expected or plan["models"] != {
        k: digest(root / k) for k in ("position.pt", "race.pt")
    }:
        raise ValueError("changed models")
    models = {}
    visits = {}
    for arm, weight in plan["arms"].items():
        nets = []
        for seed in plan["seeds"]:
            path = folder / f"{arm}-{seed}.pt"
            if expected.get(path.name) != digest(path):
                raise ValueError("wrong weights")
            data = torch.load(path, map_location="cpu", weights_only=True)
            if data["arm"] != arm or data["seed"] != seed or data["spec"] != plan:
                raise ValueError("wrong model")
            epochs = data["history"]
            counts = [r["visits"] for r in epochs]
            if (
                len(epochs) != plan["epochs"]
                or visits.setdefault(seed, counts) != counts
                or any(
                    r["epoch"] != i + 1 or (r["future_pairs"] > 0) != bool(weight)
                    for i, r in enumerate(epochs)
                )
            ):
                raise ValueError("unmatched training volume or latent supervision")
            net = Joint(width)
            net.load_state_dict(data["net"])
            nets.append(net.eval())
        models[arm] = nets
    return models


def match_views(root, source):
    folder = root / f"views-{LIMIT}"
    info = read(folder / "result.json")
    settings = read(folder / "settings.json")
    if (
        info["settings"] != digest(folder / "settings.json")
        or settings["shards"] != source["shards"]
    ):
        raise ValueError("different reference trajectories")
    expected = {}
    for i in range(SPLIT, LIMIT):
        p = folder / f"{i:03}.npz"
        if info["hashes"][i] != digest(p):
            raise ValueError("changed original views")
        with np.load(p, allow_pickle=False) as f:
            scores = 1 / (1 + np.exp(-f["x"].astype(np.float64)))
            guide = 0.65 * scores[:, :, :4].mean(-1) + 0.35 * scores[:, :, 4:7].mean(-1)
            for s, t, a, h, y, v in zip(
                f["deal"], f["turn"], f["seat"], f["depth"], f["y"], guide, strict=True
            ):
                key = int(s), int(t), int(a), int(h)
                if key in expected:
                    raise ValueError("duplicate decision")
                expected[key] = (y[1] - y[0], v[1] - v[0])
    return expected


@torch.no_grad()
def run(root):
    torch.set_num_threads(1)
    folder = root / "joint-38"
    data = root / "siblings-38"
    source = read(data / "settings.json")
    meta = read(data / "result.json")
    plan = read(folder / "settings.json")
    report = read(folder / "result.json")
    if (
        plan["features"] != digest(data / "settings.json")
        or plan["split"] != SPLIT
        or plan["limit"] != LIMIT
        or any(
            digest(Path(__file__).with_name(p)) != sha
            for p, sha in plan["source"].items()
        )
        or report["plan"] != digest(folder / "settings.json")
        or report["predictions"] != digest(folder / "predictions.npz")
        or read(folder / "dataset/settings.json")
        != {"plan": report["plan"], "data": digest(data / "result.json")}
    ):
        raise ValueError("changed data or specification")
    mapping = groups(meta["parts"], SPLIT)
    expected = match_views(root, source)
    with np.load(folder / "predictions.npz", allow_pickle=False) as archive:
        scores = {k: archive[k] for k in archive.files}
    guide = Guide(root)
    models = None
    n = 0
    checked = 0
    max_error = 0
    for j in range(LIMIT):
        path = data / f"{j:03}.npz"
        if digest(path) != meta["parts"][j]["sha"]:
            raise ValueError("changed input shard")
        with np.load(path, allow_pickle=False) as f:
            if any(mapping[d][0] != j for d in np.unique(f["deal"])):
                raise ValueError("deal in wrong split")
            if j < SPLIT:
                continue
            x = torch.from_numpy(f["x"])
            if models is None:
                models = checkpoints(root, folder, plan, report, x.size(1))
            q = f["queries"]
            block = slice(n, n + len(q))
            n += len(q)
            mask = (q >= 0).all(-1)
            if not np.array_equal(mask, scores["mask"][block]):
                raise ValueError("wrong missingness")
            for k in ("root_deal", "root_turn", "root_seat", "outcome"):
                if not np.array_equal(scores[k][block], f[k]):
                    raise ValueError("wrong root labels")
            if not np.array_equal(
                [mapping[d][1] for d in f["root_deal"]], scores["group"][block]
            ):
                raise ValueError("changed matchup groups")
            ids = q[mask]
            g = guide(x)[ids]
            got = {"guide": (g[:, 1] - g[:, 0]).numpy()}
            for k, nets in models.items():
                parts = []
                for net in nets:
                    # Swap the alternatives and recover the original orientation.
                    z = net.body(x)[ids].flip(1)
                    logits, _ = net.joint(z, g.flip(1))
                    p = logits.double().softmax(-1)
                    parts.append((p[:, 1] - p[:, 2]).numpy())
                got[k] = np.mean(parts, axis=0)
            for k, value in got.items():
                saved = scores[k][block]
                if not np.isnan(saved[~mask]).all() or not np.allclose(
                    value, saved[mask], atol=2e-6, rtol=0
                ):
                    raise ValueError("could not reproduce predictions")
                max_error = max(max_error, float(np.max(np.abs(value - saved[mask]))))
            for i, h in zip(*np.nonzero(mask)):
                key = tuple(
                    int(scores[k][block][i])
                    for k in ("root_deal", "root_turn", "root_seat")
                ) + (1 + 2 * h,)
                label, value = expected.pop(key)
                if (
                    scores["outcome"][block][i] != label
                    or abs(scores["guide"][block][i, h] - value) > 2e-6
                ):
                    raise ValueError("earlier archive disagrees")
                checked += 1
    if expected or n != len(scores["mask"]):
        raise ValueError("missing decision records")
    valid = scores["mask"].all(1)
    y = scores["outcome"][valid]
    primary = report["results"]["average"]
    if primary["decisions"] != len(y):
        raise ValueError("wrong denominator")
    for k in ("guide", *models):
        pred = scores[k][valid].mean(1)
        result = primary[k]
        use = pred >= plan["margin"]
        if (
            float(y[use].sum()) != result["net"]
            or int((use & (y == 1)).sum()) != result["rescued"]
            or int((use & (y == -1)).sum()) != result["lost"]
            or abs(float(np.mean((pred - y) ** 2)) - result["mse"]) > 1e-9
        ):
            raise ValueError("changed primary results")
    result = dict(
        report=digest(folder / "result.json"),
        code=digest(__file__),
        views=checked,
        decisions=len(y),
        matchups=len(np.unique(scores["group"][valid])),
        max_error=max_error,
    )
    (folder / "audit.json").write_text(json.dumps(result, indent=2) + "\n")
    print(result)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    run(**vars(p.parse_args()))
