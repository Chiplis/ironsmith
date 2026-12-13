"""Imitate the duel teacher or combat search, with complete games held out. Only PyTorch is needed."""
import argparse
import json
import math
from pathlib import Path

import torch
from torch import nn

SCHEMA = "ironsmith-duel-v1"
SPELL_SCHEMA = "ironsmith-duel-spells-v3"
KINDS = ("priority", "attack", "block", "target")
FEATURES, WIDTH = 20, 32
INPUTS = {SCHEMA: FEATURES, SPELL_SCHEMA: 28}


def read_games(path):
    seen = set()
    schema = None
    train, validation = [], []
    with path.open() as source:
        for line in source:
            game = json.loads(line)
            schema = schema or game["schema"]
            if schema not in INPUTS or game["schema"] != schema or game["winner"] not in (0, 1, None):
                raise ValueError("incompatible or incomplete game")
            seed = game["seed"]
            if type(seed) is not int or seed < 0 or seed in seen:
                raise ValueError(f"invalid or repeated seed {seed}")
            seen.add(seed)
            # Same split after appending games or warm-starting a later run.
            # Modulo five covers both parities of the two deck assignments.
            bucket = validation if seed % 5 == 0 else train
            for sample in game["samples"]:
                rows, chosen, kind = sample["rows"], sample["chosen"], sample["kind"]
                if (len(rows) < 2 or not 0 <= chosen < len(rows)
                        or kind not in range(3 if schema == SCHEMA else 4)
                        or any(len(row) != INPUTS[schema] or not all(map(math.isfinite, row))
                               for row in rows)):
                    raise ValueError(f"invalid menu for seed {seed}")
                bucket.append((rows, chosen, kind))
    if not train or not validation:
        raise ValueError("need training and validation choices, use at least five consecutive seeds")
    return train, validation, sorted(seen)


def tensors(samples, device):
    # Pad variable-length menus to a rectangular tensor. Only the legal
    # options enter the softmax, so padding receives no gradients.
    rows, choices, kinds = zip(*samples)
    lengths = torch.tensor([len(menu) for menu in rows])
    features = nn.utils.rnn.pad_sequence(
        [torch.tensor(menu, dtype=torch.float32) for menu in rows], batch_first=True
    )
    mask = torch.arange(features.size(1))[None, :] < lengths[:, None]
    return (features.to(device), mask.to(device), torch.tensor(choices, device=device),
            torch.tensor(kinds))


def logits(model, features, mask):
    return model(features).squeeze(-1).masked_fill(~mask, -torch.inf)


@torch.no_grad()
def evaluate(model, batch):
    features, mask, targets, kinds = batch
    scores = logits(model, features, mask)
    right = (scores.argmax(dim=1) == targets).cpu().float()
    metrics = {
        "cross_entropy": nn.functional.cross_entropy(scores, targets).item(),
        "agreement": right.mean().item(),
        "uniform_expected": mask.cpu().sum(dim=1).float().reciprocal().mean().item(),
        "by_kind": {},
    }
    for index, kind in enumerate(KINDS):
        subset = right[kinds == index]
        if len(subset):
            metrics["by_kind"][kind] = {"menus": len(subset), "agreement": subset.mean().item()}
    return metrics


def make_model(init, features=FEATURES):
    model = nn.Sequential(nn.Linear(features, WIDTH), nn.ReLU(), nn.Linear(WIDTH, 1, bias=False))
    if init:
        state = json.loads(init.read_text())
        if state["schema"] == "ironsmith-duel-v2":
            state = state["policy"]
        old = INPUTS.get(state["schema"])
        if old is None or old > features:
            raise ValueError("incompatible model")
        weight = torch.tensor(state["input"], dtype=torch.float32)
        if weight.shape != (WIDTH, old):
            raise ValueError("invalid policy shape")
        model.load_state_dict({
            "0.weight": nn.functional.pad(weight, (0, features - old)),
            "0.bias": torch.tensor(state["bias"]),
            "2.weight": torch.tensor([state["output"]]),
        })
    return model


@torch.no_grad()
def export(model, validation, path, report):
    model = model.cpu()
    features, mask, _, _ = validation
    # A few actual rows exercise the Rust implementation on load.
    probes = features.cpu()[mask.cpu()]
    probes = probes[::max(1, len(probes) // 16)][:16]
    schema = SPELL_SCHEMA if features.size(-1) == INPUTS[SPELL_SCHEMA] else SCHEMA
    state = export_weights(model, probes, schema, report)
    path.write_text(json.dumps(state, allow_nan=False) + "\n")


@torch.no_grad()
def export_weights(model, probes, schema, report):
    """Both native scorers use the same dense layout with separate schemas."""
    scores = model(probes).flatten().tolist()
    return {
        "schema": schema,
        "input": model[0].weight.tolist(),
        "bias": model[0].bias.tolist(),
        "output": model[2].weight[0].tolist(),
        "checks": list(zip(probes.tolist(), scores)),
        "training": report,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("games", type=Path)
    parser.add_argument("model", type=Path)
    parser.add_argument("--init", type=Path, help="warm-start from an existing exported policy")
    parser.add_argument("--epochs", type=int, default=20)
    parser.add_argument("--seed", type=int, default=7)
    parser.add_argument("--device", choices=["cpu", "mps", "cuda"], default="cpu")
    args = parser.parse_args()
    if args.epochs < 1 or args.model.resolve() in (args.games.resolve(), args.init and args.init.resolve()):
        parser.error("choose a positive epoch count and a separate output file")
    torch.set_num_threads(1)
    torch.manual_seed(args.seed)
    train, validation, seeds = read_games(args.games)
    features = len(train[0][0][0])
    model = make_model(args.init, features).to(args.device)
    train_x, train_mask, train_y, _ = tensors(train, args.device)
    valid = tensors(validation, args.device)
    initial = evaluate(model, valid)
    optimizer = torch.optim.AdamW(model.parameters(), lr=0.005)
    for _ in range(args.epochs):
        for ids in torch.randperm(len(train)).split(128):
            ids = ids.to(args.device)
            scores = logits(model, train_x[ids], train_mask[ids])
            loss = nn.functional.cross_entropy(scores, train_y[ids])
            optimizer.zero_grad(set_to_none=True)
            loss.backward()
            optimizer.step()
    report = {
        "training_games": sum(seed % 5 != 0 for seed in seeds),
        "validation_games": sum(seed % 5 == 0 for seed in seeds),
        "training_menus": len(train), "validation_menus": len(validation),
        "epochs": args.epochs, "seed": args.seed, "device": args.device,
        "initial": initial, "final": evaluate(model, valid),
    }
    export(model, valid, args.model, report)
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
