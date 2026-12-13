"""Fit the active player's expected score from public post-combat snapshots."""
import argparse
import json
import math
from pathlib import Path

import torch
from torch.nn import functional as F

import train

VALUE_SCHEMA = "ironsmith-postcombat-v1"
BUNDLE = "ironsmith-duel-v2"


def load_boards(path):
    seen = set()
    training, held_out = [], []
    with path.open() as source:
        for line in source:
            game = json.loads(line)
            winner, seed = game["winner"], game["seed"]
            if (game["schema"] != VALUE_SCHEMA or winner not in (0, 1, None)
                    or type(seed) is not int or seed < 0 or seed in seen or not game["boards"]):
                raise ValueError(f"invalid or duplicate self-play game {seed}")
            seen.add(seed)
            split = held_out if seed % 5 == 0 else training
            for active, board in game["boards"]:
                if (active not in (0, 1) or len(board) != train.FEATURES
                        or not all(map(math.isfinite, board))):
                    raise ValueError(f"invalid board in game {seed}")
                target = 0.5 if winner is None else float(winner == active)
                split.append((board, target))
    if not training or not held_out:
        raise ValueError("need a game in both splits, use at least five consecutive seeds")
    return training, held_out, seen


def tensors(samples, device):
    boards, results = zip(*samples)
    return (torch.tensor(boards, dtype=torch.float32, device=device),
            torch.tensor(results, dtype=torch.float32, device=device))


@torch.no_grad()
def metrics(scores, targets):
    decisive = targets != 0.5
    correct = (scores[decisive] >= 0) == (targets[decisive] == 1)
    return {
        "log_loss": F.binary_cross_entropy_with_logits(scores, targets).item(),
        "brier": F.mse_loss(scores.sigmoid(), targets).item(),
        "accuracy": correct.float().mean().item() if len(correct) else None,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("games", type=Path)
    parser.add_argument("policy", type=Path, help="frozen policy or an existing bundle")
    parser.add_argument("output", type=Path)
    parser.add_argument("--epochs", type=int, default=20)
    parser.add_argument("--seed", type=int, default=17)
    parser.add_argument("--device", choices=["cpu", "mps", "cuda"], default="cpu")
    args = parser.parse_args()
    if args.epochs <= 0 or args.output.resolve() in (args.games.resolve(), args.policy.resolve()):
        parser.error("choose positive epochs and a separate output path")
    torch.set_num_threads(1)
    torch.manual_seed(args.seed)
    previous = None
    policy = json.loads(args.policy.read_text())
    # Frozen tactical weights live at the root of both standalone and
    # search checkpoints so that refitting value cannot silently drop them.
    extended = {}
    if "mechanics" in policy:
        extended["mechanics"] = policy.pop("mechanics")
    if policy["schema"] == BUNDLE:
        extended.update({k: policy[k] for k in ("opponent", "reply_weight") if k in policy})
        previous = policy["value"]
        policy = policy["policy"]
    if policy["schema"] not in train.INPUTS:
        parser.error("incompatible policy")
    training, held_out, seeds = load_boards(args.games)
    x, y = tensors(training, args.device)
    valid, targets = tensors(held_out, args.device)
    model = train.make_model(None).to(args.device)
    optimizer = torch.optim.AdamW(model.parameters(), lr=0.003)
    for _ in range(args.epochs):
        for ids in torch.randperm(len(x)).split(128):
            ids = ids.to(args.device)
            loss = F.binary_cross_entropy_with_logits(model(x[ids]).flatten(), y[ids])
            optimizer.zero_grad(set_to_none=True)
            loss.backward()
            optimizer.step()
    model = model.cpu().eval()
    valid, targets = valid.cpu(), targets.cpu()
    report = {
        "training_games": sum(s % 5 != 0 for s in seeds),
        "validation_games": sum(s % 5 == 0 for s in seeds),
        "training_boards": len(training), "validation_boards": len(held_out),
        "epochs": args.epochs, "seed": args.seed, "device": args.device,
        "constant": metrics(y.cpu().mean().clamp(1e-6, 1-1e-6).logit().expand_as(targets), targets),
        "held_out": metrics(model(valid).flatten(), targets),
    }
    if previous is not None:
        if previous["schema"] != VALUE_SCHEMA:
            parser.error("incompatible previous evaluator")
        old = train.make_model(None)
        old.load_state_dict({"0.weight": torch.tensor(previous["input"]),
                             "0.bias": torch.tensor(previous["bias"]),
                             "2.weight": torch.tensor([previous["output"]])})
        report["previous_on_held_out"] = metrics(old(valid).flatten(), targets)
    probes = valid[::max(1, len(valid)//16)][:16]
    bundle = {"schema": BUNDLE, "policy": policy, **extended,
              "value": train.export_weights(model, probes, VALUE_SCHEMA, report)}
    args.output.write_text(json.dumps(bundle, allow_nan=False) + "\n")
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
