"""Score the action and position heads on withheld training-list pairs."""

import argparse
from collections import Counter
import json
from pathlib import Path

import torch
from torch.nn import functional as F

from jepa_card_player import CardPlayer, model_path
from jepa_card_train import files, load, inputs
from jepa_features import digest


def measure(scores, prediction, change):
    if not torch.isfinite(prediction).all():
        raise ValueError("nonfinite action estimate")
    scores["pairs"] += len(change)
    scores["flips"] += int((change != 0).sum())
    scores["rescues"] += int((change > 0).sum())
    scores["harms"] += int((change < 0).sum())
    scores["rescues_found"] += int(((change > 0) & (prediction > 0)).sum())
    scores["harms_avoided"] += int(((change < 0) & (prediction < 0)).sum())
    scores["false_positives"] += int(((change < 0) & (prediction > 0)).sum())
    scores["ties"] += int(((change != 0) & (prediction == 0)).sum())
    scores["recommended"] += int((prediction > 0).sum())
    scores["squared_error"] += float(((change - prediction) ** 2).sum())


def report(s):
    if not s["pairs"]:
        return {}
    result = dict(**s, mse=s["squared_error"] / s["pairs"])
    if s["rescues"] and s["harms"]:
        result["balanced_ordering"] = 0.5 * (
            s["rescues_found"] / s["rescues"] + s["harms_avoided"] / s["harms"]
        )
    return result


@torch.inference_mode()
def evaluate(net, shard, totals):
    rows = shard["examples"]
    rows = rows[(rows["fold"] == 2) & (rows["base"] != rows["action"])]
    for start in range(0, len(rows), 64):
        data = rows[start : start + 64]
        delta = torch.tensor((data["winner"] - data["teacher"]).copy())
        obs = inputs(shard, data["state"], data["seat"])
        slots = torch.tensor(
            [[a, b] for a, b in zip(data["action"], data["base"])], dtype=torch.long
        )
        tokens, z = net.encoder(obs)
        actions = net.select(tokens, slots)
        q = []
        for h in (0, 1):
            predicted, estimate = net.forecast(
                z[:, None].expand_as(actions), actions, torch.full((len(data), 1), h)
            )
            q.append(estimate.sigmoid())
            # Compare only actual future views at exactly the requested turn,
            # excluding terminal branches from the leaf comparison.
            a, b = data["future"][:, h], data["reference"][:, h]
            take = (a >= 0) & (b >= 0)
            if not take.any():
                continue
            alt, ref = [
                net.encoder(inputs(shard, x[take], data["seat"][take]))[1]
                for x in (a, b)
            ]
            effect = net.value(alt).sigmoid() - net.value(ref).sigmoid()
            measure(totals[f"leaf_{1+2*h}"], effect.flatten(), delta[take])
            distinct = (alt - ref).square().sum(-1) > 1e-5
            if distinct.any():
                pair = predicted[take]
                score = F.cosine_similarity(pair[:, 0] - pair[:, 1], alt - ref, dim=1)
                t = totals[f"alignment_{1+2*h}"]
                t["pairs"] += int(distinct.sum())
                t["correct"] += int((score[distinct] > 0).sum())
        outcome = torch.stack(q).mean(0)
        measure(totals["action"], outcome[:, 0] - outcome[:, 1], delta)


def score(root, names, sets, limit):
    paths = files(root, sets, limit)
    models, totals = {}, {}
    result = dict(shards=[sha for _, sha in paths], runs={}, evaluator=digest(__file__))
    for name in names:
        path = model_path(root, name)
        cfg = json.loads((path.parent / "settings.json").read_text())
        if cfg["full"] or cfg["smoke"] or cfg["steps"]:
            raise ValueError("requires deck-disjoint training")
        if (
            digest(path)
            != json.loads((path.parent / "result.json").read_text())["sha256"]
        ):
            raise ValueError("changed checkpoint")
        models[name] = CardPlayer(None, path).net
        totals[name] = {
            key: Counter()
            for key in ("action", "leaf_1", "leaf_3", "alignment_1", "alignment_3")
        }
    for p, _ in paths:
        shard = load(p)
        for name, net in models.items():
            evaluate(net, shard, totals[name])
    for name, t in totals.items():
        summary = {
            k: report(v) if not k.startswith("alignment") else dict(v)
            for k, v in t.items()
        }
        result["runs"][name] = dict(
            checkpoint=digest(model_path(root, name)), **summary
        )
        print(name, summary["action"], flush=True)
    return result


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("names", nargs="+")
    p.add_argument("--sets", type=int, default=1)
    p.add_argument("--limit", type=int, default=0)
    args = p.parse_args()
    stats = score(args.root, args.names, args.sets, args.limit)
    args.out.write_text(json.dumps(stats, indent=2) + "\n")
