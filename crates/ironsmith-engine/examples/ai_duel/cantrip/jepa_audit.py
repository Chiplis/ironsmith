"""Validate direct inference and test action-to-future matching on paired simulations."""

from collections import defaultdict, Counter
from pathlib import Path
import argparse, json, gzip
import numpy as np
import torch
from torch.nn import functional as F
from jepa_features import BASE, encode, unpack, restore, digest, PASS, vocabulary_hash
from jepa_policy import Planner, LATENT
from volume import draws


def checkpoints(files):
    out = {}
    for file in files:
        info = torch.load(file, weights_only=True, map_location="cpu")
        if info["base"] != digest(BASE) or info["vocab"] != vocabulary_hash():
            raise ValueError("wrong encoder")
        compact = info.get("compact", False)
        net = Planner(width=64 if compact else 96, compact=compact)
        net.load_state_dict(info["net"])
        out[str(file)] = net.eval()
    return out


@torch.no_grad()
def features(net, rows):
    parts = []
    for i in range(0, len(rows), 96):
        raw = [bytes.fromhex(r["x"]) for r in rows[i : i + 96]]
        parts.append(encode(net, unpack(raw)))
    return {
        k: torch.from_numpy(np.concatenate([v[k] for v in parts])) for k in parts[0]
    }


@torch.no_grad()
def predict(nets, encoder, d, remove_match=False):
    counts = d["count"]
    offsets = counts.cumsum(0) - counts
    total = len(d["option"])
    pred = {
        name: dict(scores=torch.empty(total), effects=torch.empty(total, 2, LATENT))
        for name in nets
    }
    for k in counts.unique().tolist():
        for i in torch.where(counts == k)[0].split(256):
            pos = offsets[i, None] + torch.arange(k)
            args = (
                d["state"][i],
                d["option"][pos],
                encoder.table[d["card"][pos]],
                d["prior"][pos],
            )
            for name, model in nets.items():
                logits, e, goal = model(*args)
                if remove_match:
                    # Frozen weights. This isolates the path at inference only.
                    cosines = (e * goal[:, None]).sum(-1)
                    logits = logits - cosines @ logits.new_tensor([4.0, 2.0])
                pred[name]["scores"][pos] = logits
                pred[name]["effects"][pos] = e
    return pred, offsets


def readout(x, y, deals):
    """Fit equal linear maps without a bias so reversing actions negates the prediction.

    Split by game. A held-out game's outcomes never fit its own map.
    Use one average eigenvalue as the ridge penalty, fixed before evaluation.
    """
    x, y = x.double(), y.double()
    estimated = torch.empty_like(y)
    for fold in (deals % 6).unique():
        test = (deals % 6) == fold
        train = ~test
        if not train.any():
            raise ValueError("need multiple game folds")
        gram = x[train].T @ x[train]
        penalty = (gram.trace() / len(gram)).clamp_min(1e-8)
        weights = torch.linalg.solve(
            gram + torch.eye(len(gram)) * penalty, x[train].T @ y[train]
        )
        estimated[test] = x[test] @ weights
    return (estimated * y).sum(1)


def score_choices(rows, ends, pred, offsets):
    # Correct two-way assignment beats the swapped assignment iff the dot
    # product of the differences is positive. Ties contribute half a point.
    positions = offsets[:, None] + torch.tensor([r["options"] for r in rows])
    stats = defaultdict(Counter)
    deals = torch.tensor([r["deal_index"] for r in rows])
    y = ends[:, 0] - ends[:, 1]
    for name, p in pred.items():
        e = p["effects"][positions, 1]
        x = e[:, 0] - e[:, 1]
        sim = (x * y).sum(1)
        if len((deals % 6).unique()) > 1:
            probe = readout(x, y, deals)
            stats[name]["linear_correct"] = float(
                (probe > 0).sum() + 0.5 * (probe == 0).sum()
            )
        for r, x in zip(rows, sim.tolist()):
            for key in (name, name + "/" + r["ask"]):
                stats[key]["n"] += 1
                stats[key]["correct"] += float(x > 0) + 0.5 * (x == 0)
                stats[key]["tie"] += int(x == 0)
    return stats


@torch.no_grad()
def matched(folder, nets, encoder):
    rows = []
    panel = draws()
    cfg = json.loads((folder / "settings.json").read_text())
    counts = Counter()
    for path in sorted(folder.glob("*.json.gz")):
        i = int(path.name[:4])
        with gzip.open(path) as f:
            g = json.load(f)
        if (
            tuple(g["pair"]) != tuple(panel[i % len(panel)])
            or g["seed"] != cfg["seed"] + i * 101
        ):
            raise ValueError("unexpected deal")
        counts["deals"] += 1
        if g["error"]:
            counts["errors"] += 1
            continue
        for r in g["rows"]:
            ends = r["ends"]
            if len(set(r["options"])) != 2:
                raise ValueError("repeated action")
            if any("winner" in end for end in ends):
                counts["terminal"] += 1
            elif ends[0]["x"] == ends[1]["x"]:
                counts["same"] += 1
            else:
                rows.append(dict(r, deal_index=i))
    if not rows:
        raise ValueError("no distinct outcomes")
    d = features(encoder, rows)
    pred, offsets = predict(nets, encoder, d)
    ends = features(encoder, [v for r in rows for v in r["ends"]])["state"][:, :LATENT]
    changes = ends.view(-1, 2, LATENT) - d["state"][:, None, :LATENT]
    stats = score_choices(rows, F.normalize(changes, dim=-1), pred, offsets)
    return dict(counts=counts, distinct=len(rows), results=stats)


@torch.no_grad()
def valid(nets, encoder, remove_match=False):
    rows = []
    for i in range(48):
        with gzip.open(f"teacher/{i:04}.json.gz") as f:
            g = json.load(f)[5]
        if g["seed"] != 125000005 + 100 * i or g["error"]:
            raise ValueError("validation")
        rows.extend(g["rows"])
    d = features(encoder, rows)
    pred, offsets = predict(nets, encoder, d, remove_match)
    scores = {k: v["scores"] for k, v in pred.items()}
    scores[BASE] = d["prior"]
    passed = d["option"][:, 64 + PASS].bool()
    stats = defaultdict(Counter)
    for i, (r, o, k) in enumerate(zip(rows, offsets.tolist(), d["count"].tolist())):
        y = r["base"]
        category = r["ask"]
        if category == "Priority":
            category = "Pass" if passed[o + y] else "Act"
        for name, l in scores.items():
            s = l[o : o + k]
            a = int(s.argmax())
            for key in [name, name + "/" + category]:
                stats[key]["n"] += 1
                stats[key]["correct"] += int(a == y)
                stats[key]["passed"] += int(passed[o + a])
                stats[key]["ce"] += float(-s.log_softmax(0)[y])
    return stats


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("output", type=Path)
    p.add_argument("models", nargs="+", type=Path)
    mode = p.add_mutually_exclusive_group()
    mode.add_argument("--branches", type=Path)
    mode.add_argument("--remove-match", action="store_true")
    args = p.parse_args()
    nets = checkpoints(args.models)
    encoder = restore(BASE)
    report = (
        matched(args.branches, nets, encoder)
        if args.branches
        else valid(nets, encoder, args.remove_match)
    )
    with args.output.open("x") as f:
        json.dump(report, f, indent=2)
    for name in [*nets, BASE]:
        s = report.get("results", report)
        if name in s:
            print(name, s[name])
