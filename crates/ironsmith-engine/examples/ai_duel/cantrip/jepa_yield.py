"""Count distinct card observations and audit selector forecasts on the random arm."""

import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path

import numpy as np
import torch

from jepa_active import read, validate, schedule
from jepa_active_report import count, metrics
from jepa_bulk import verified
from jepa_card_player import CardPlayer, model_path
from jepa_card_train import files
from jepa_features import digest
from jepa_impact import Impact, features, public


def inventory(root, limit, bulk, bulk_limit):
    paths = files(root, 1, limit)
    for i in range(1, bulk + 1):
        paths.extend(verified(root, i, bulk_limit))
    total = Counter()
    unique = []
    eligible = []
    for path, _ in paths:
        with np.load(path, allow_pickle=False) as data:
            ids = data["ids"]
            rows = data["examples"]
        unique.append(ids)
        total["examples"] += len(rows)
        total["states_before_cross_shard_deduplication"] += len(ids)
        total["deals_with_examples"] += len(np.unique(rows["deal"]))
        pairs = rows["action"] != rows["base"]
        for name, mask in (("all", pairs), ("fit", pairs & (rows["fold"] == 0))):
            matched = rows[mask]
            total[name + "_pairs"] += len(matched)
            total[name + "_rescues"] += int(
                ((matched["winner"] == 1) & (matched["teacher"] != 1)).sum()
            )
            total[name + "_harms"] += int(
                ((matched["winner"] != 1) & (matched["teacher"] == 1)).sum()
            )
        sample = rows[rows["fold"] == 0]
        indices = np.concatenate(
            [sample[k].reshape(-1) for k in ("state", "future", "reference")]
        )
        eligible.append(ids[np.unique(indices[indices >= 0])])
    total["distinct"] = len(np.unique(np.concatenate(unique)))
    total["fit_distinct"] = len(np.unique(np.concatenate(eligible)))
    return dict(shards={str(p.relative_to(root)): s for p, s in paths}, counts=total)


def calibration(y, p):
    truth = np.eye(3)[y]
    n = len(y)
    if len(p) != n or not np.isfinite(p).all() or not np.allclose(p[:, :3].sum(1), 1):
        raise ValueError("bad impact scores")
    top = np.argsort(-p[:, 5], kind="stable")[: (n + 3) // 4]
    return dict(
        n=n,
        actual=truth.mean(0).tolist(),
        forecast=p[:, :3].mean(0).tolist(),
        brier=float(((p[:, :3] - truth) ** 2).sum(axis=1).mean()),
        logloss=float(-np.log(p[np.arange(n), y].clip(1e-9, 1)).mean()),
        top_quarter=len(top),
        top_quarter_rescues=int((y[top] == 0).sum()),
        top_quarter_changes=int((y[top] != 2).sum()),
    )


def audit(root, folder):
    info = json.loads((folder / "result.json").read_text())
    cfg = json.loads((folder / "settings.json").read_text())
    path = root / cfg["selector"] / "impact.pt"
    plan = cfg["plan"]
    if (
        info["settings"] != digest(folder / "settings.json")
        or digest(path) != cfg["impact"]
        or plan != schedule((plan[0]["seed"] - 240000000) // 101, len(plan))
        or any(digest(k) != v for k, v in cfg["files"].items())
    ):
        raise ValueError("changed acquisition study")
    state = torch.load(path, map_location="cpu", weights_only=True)
    head = Impact(state)
    ckpt = model_path(root, state["meta"]["model"])
    if digest(ckpt) != state["meta"]["checkpoint"]:
        raise ValueError("changed impact model")
    net = CardPlayer(None, ckpt).net
    examples = []
    labels = []
    result = dict(sha256=digest(folder / "result.json"))
    for index, arm in enumerate(("active", "uniform")):
        families = defaultdict(Counter)
        rows = []
        for i, job in enumerate(plan):
            name = folder / f"{i:05}-{index}.npz"
            if digest(name) != info["files"][name.name]:
                raise ValueError("changed raw record")
            g, blobs = read(name)
            validate(g)
            if (
                job["pair"] != g["pair"]
                or job["seed"] != g["seed"]
                or g["uniform"] != bool(index)
            ):
                raise ValueError("wrong deal")
            rows.append(count(g))
            for r in g.get("trials", []):
                if "winner" not in r.get("end", {}):
                    continue
                seat = r["row"]["actor"]
                before = g["end"]["winner"] == seat
                after = r["end"]["winner"] == seat
                label = 0 if after and not before else 1 if before and not after else 2
                f = families["/".join(r["actions"])]
                f["total"] += 1
                f[("rescues", "harms", "unchanged")[label]] += 1
                if index == 1:
                    examples.append(
                        public(r["row"], r["other"], r["actions"], blobs[r["row"]["x"]])
                    )
                    labels.append(label)
        if metrics(rows) != info[arm]:
            raise ValueError("discovery metrics did not reproduce")
        result[arm] = families
    if examples:
        pred = np.concatenate(
            [
                head.predict(features(net, examples[i : i + 64]))
                for i in range(0, len(examples), 64)
            ]
        )
        result["uniform_forecasts"] = calibration(np.asarray(labels), pred)
    return result


def report(root, out, limit, bulk, bulk_limit, active):
    torch.set_num_threads(1)
    data = inventory(root, limit, bulk, bulk_limit)
    print(data["counts"], flush=True)
    data["studies"] = {}
    for name in active:
        trial = audit(root, root / name)
        print(name, trial.get("uniform_forecasts"), flush=True)
        data["studies"][name] = trial
    data["code"] = digest(__file__)
    out.write_text(json.dumps(data, indent=2) + "\n")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--limit", type=int, default=0)
    p.add_argument("--bulk", type=int, default=0)
    p.add_argument("--bulk-limit", type=int, default=0)
    p.add_argument("--active", nargs="*", default=[])
    report(**vars(p.parse_args()))
