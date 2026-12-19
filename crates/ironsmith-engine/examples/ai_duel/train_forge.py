"""Train the duel policy with Forge as the teacher, optionally mixed with outcome learning.

Reads `ai_duel forge-teacher record|dagger` output (any number of files, so DAgger
rounds aggregate). Each sample is a menu of option rows, Forge's choice
("chosen"), the move actually played, and the decision source.

Loss = imitation * weighted cross-entropy toward Forge's choice
     + (1 - imitation) * policy gradient on the played move of DAgger samples,
       using the game result of that seat as the return.

Weights: samples Forge did not make are dropped; handlers listed in --partial
(ports marked partial) get --partial-weight; Forge passes get --pass-weight.
With --epochs 0 and --init it only evaluates: agreement overall, by decision
kind and by Forge handler, which shows where the student differs from Forge.
"""
import argparse
import json
import math
from collections import defaultdict
from pathlib import Path

import torch
from torch import nn

import train

TEACHER = "forge-teacher-v1"


def read_games(paths, partial, partial_weight, pass_weight):
    train_set, validation, seeds = [], [], set()
    schema = None
    for path in paths:
        with path.open() as source:
            for line in source:
                game = json.loads(line)
                if game.get("teacher") != TEACHER:
                    raise ValueError(f"{path}: not forge-teacher output")
                schema = schema or game["schema"]
                if game["schema"] != schema:
                    raise ValueError("mixed policy schemas")
                seed, winner = game["seed"], game["winner"]
                seeds.add(seed)
                dagger = game["mode"] == "dagger"
                bucket = validation if seed % 5 == 0 else train_set
                for s in game["samples"]:
                    # Other recorders (exploration, planners) share the list.
                    source = s.get("source", {}) if isinstance(s, dict) else {}
                    if source.get("origin") != "Forge" or "rows" not in s:
                        continue
                    rows, chosen, kind = s["rows"], s["chosen"], s["kind"]
                    if (len(rows) < 2 or not 0 <= chosen < len(rows)
                            or any(len(r) != train.INPUTS[schema] or not all(map(math.isfinite, r))
                                   for r in rows)):
                        raise ValueError(f"invalid menu for seed {seed}")
                    handler = source.get("handler", "?")
                    weight = 1.0
                    if handler in partial:
                        weight *= partial_weight
                    if handler == "pass":
                        weight *= pass_weight
                    played = s.get("played", chosen)
                    outcome = 0.0 if winner is None else (1.0 if winner == s["seat"] else -1.0)
                    bucket.append({
                        "rows": rows, "chosen": chosen, "kind": kind, "weight": weight,
                        "played": played, "outcome": outcome if dagger else 0.0,
                        "on_policy": dagger, "handler": handler,
                    })
    if not train_set or not validation:
        raise ValueError("need training and validation menus, use at least five consecutive seeds")
    return schema, train_set, validation, sorted(seeds)


def batch(samples, device):
    features, mask, chosen, kinds = train.tensors(
        [(s["rows"], s["chosen"], s["kind"]) for s in samples], device)
    extra = {key: torch.tensor([s[key] for s in samples], dtype=dtype, device=device)
             for key, dtype in (("weight", torch.float32), ("played", torch.long),
                                ("outcome", torch.float32), ("on_policy", torch.bool))}
    return features, mask, chosen, kinds, extra


@torch.no_grad()
def evaluate(model, samples, data):
    features, mask, chosen, kinds, extra = data
    scores = train.logits(model, features, mask)
    pick = scores.argmax(dim=1)
    right = (pick == chosen).cpu().float()
    report = {
        "menus": len(samples),
        "agreement": right.mean().item(),
        "weighted_cross_entropy": (nn.functional.cross_entropy(scores, chosen, reduction="none")
                                   * extra["weight"]).sum().item() / extra["weight"].sum().item(),
        "uniform_expected": mask.cpu().sum(dim=1).float().reciprocal().mean().item(),
        "by_kind": {}, "by_handler": {},
    }
    groups = defaultdict(list)
    for i, s in enumerate(samples):
        groups[("by_kind", train.KINDS[s["kind"]])].append(i)
        groups[("by_handler", s["handler"])].append(i)
    for (field, key), ids in sorted(groups.items()):
        report[field][key] = {"menus": len(ids), "agreement": right[ids].mean().item()}
    on_policy = extra["on_policy"].cpu()
    if on_policy.any():
        # How often the student's own move already matched Forge on the
        # positions the student reached.
        report["played_matches_forge"] = (extra["played"].cpu() == chosen.cpu())[on_policy].float().mean().item()
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("games", type=Path, nargs="+")
    parser.add_argument("--out", type=Path, required=True, help="exported policy, or the report with --epochs 0")
    parser.add_argument("--init", type=Path, help="warm-start from an exported policy")
    parser.add_argument("--epochs", type=int, default=20)
    parser.add_argument("--imitation", type=float, default=1.0, help="1 = pure imitation of Forge")
    parser.add_argument("--pass-weight", type=float, default=0.3)
    parser.add_argument("--partial", type=Path, help="handler names marked partial, one per line")
    parser.add_argument("--partial-weight", type=float, default=0.25)
    parser.add_argument("--lr", type=float, default=0.005)
    parser.add_argument("--seed", type=int, default=7)
    parser.add_argument("--device", choices=["cpu", "mps", "cuda"], default="cpu")
    args = parser.parse_args()
    if not 0 <= args.imitation <= 1 or args.epochs < 0 or (args.epochs == 0 and not args.init):
        parser.error("imitation must be in [0, 1]; evaluation (--epochs 0) needs --init")
    partial = set(args.partial.read_text().split()) if args.partial else set()
    torch.set_num_threads(1)
    torch.manual_seed(args.seed)
    schema, train_set, validation, seeds = read_games(args.games, partial, args.partial_weight,
                                                      args.pass_weight)
    features = train.INPUTS[schema]
    model = train.make_model(args.init, features).to(args.device)
    train_data = batch(train_set, args.device)
    valid_data = batch(validation, args.device)
    initial = evaluate(model, validation, valid_data)
    if args.epochs == 0:
        args.out.write_text(json.dumps(initial, indent=2) + "\n")
        print(json.dumps(initial, indent=2))
        return
    x, mask, chosen, _, extra = train_data
    optimizer = torch.optim.AdamW(model.parameters(), lr=args.lr)
    for _ in range(args.epochs):
        for ids in torch.randperm(len(train_set)).split(128):
            ids = ids.to(args.device)
            scores = train.logits(model, x[ids], mask[ids])
            weight = extra["weight"][ids]
            imitation = (nn.functional.cross_entropy(scores, chosen[ids], reduction="none")
                         * weight).sum() / weight.sum()
            loss = args.imitation * imitation
            if args.imitation < 1:
                live = extra["on_policy"][ids] & (extra["outcome"][ids] != 0)
                if live.any():
                    logp = scores.log_softmax(dim=1).gather(1, extra["played"][ids][:, None])[:, 0]
                    gradient = -(extra["outcome"][ids] * logp)[live].mean()
                    loss = loss + (1 - args.imitation) * gradient
            optimizer.zero_grad(set_to_none=True)
            loss.backward()
            optimizer.step()
    report = {
        "teacher": TEACHER, "games": [str(p) for p in args.games],
        "training_games": sum(s % 5 != 0 for s in seeds),
        "validation_games": sum(s % 5 == 0 for s in seeds),
        "training_menus": len(train_set), "validation_menus": len(validation),
        "epochs": args.epochs, "imitation": args.imitation, "pass_weight": args.pass_weight,
        "partial_handlers": sorted(partial), "partial_weight": args.partial_weight,
        "seed": args.seed, "device": args.device,
        "initial": initial, "final": evaluate(model, validation, valid_data),
    }
    train.export(model, valid_data[:2] + (None, None), args.out, report)
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
