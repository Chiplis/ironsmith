"""Distill a search menu into a scorer for complete combat declarations."""
import json
import math

import torch
from torch.nn import functional as F

import train

SCHEMA = "ironsmith-combat-plan-v1"
FEATURES = 32
OPPONENT = "ironsmith-block-response-v1"


def read_games(path):
    seen = set()
    training, held_out = [], []
    with path.open() as source:
        for line in source:
            game = json.loads(line)
            seed = game["seed"]
            counts = game["labelled"] if game.get("teacher") == "cantrip-tiny" else game["searched"]
            if (game["schema"] != SCHEMA or game["winner"] not in (None, 0, 1)
                    or type(seed) is not int or seed < 0 or seed in seen
                    or len(game["samples"]) != sum(counts)):
                raise ValueError(f"incomplete or repeated plan game {seed}")
            seen.add(seed)
            bucket = held_out if seed % 5 == 0 else training
            for sample in game["samples"]:
                rows, scores = sample["rows"], sample["scores"]
                prior, chosen, kind = sample["prior"], sample["chosen"], sample["kind"]
                if (kind not in (1, 2) or len(rows) < 2 or len(rows) != len(scores)
                        or not 0 <= prior < len(rows) or not all(map(math.isfinite, scores))
                        or chosen != max(range(len(scores)), key=scores.__getitem__)
                        or any(len(r) != FEATURES or not all(map(math.isfinite, r)) for r in rows)):
                    raise ValueError(f"invalid plan menu for seed {seed}")
                bucket.append((rows, chosen, kind, scores, prior))
    if not training or not held_out:
        raise ValueError("need whole games with decisions in both splits")
    return training, held_out, seen


def tensors(samples, device):
    x, mask, labels, kinds = train.tensors([s[:3] for s in samples], device)
    scores = torch.nn.utils.rnn.pad_sequence(
        [torch.tensor(s[3], dtype=torch.float32) for s in samples], batch_first=True
    ).to(device)
    prior = torch.tensor([s[4] for s in samples])
    return x, mask, labels, kinds, scores, prior


def targets(scores, mask, labels):
    # Preserve near-ties and the expert's preference for the incumbent.
    # Padded declarations have exactly zero probability.
    soft = (scores.masked_fill(~mask, -torch.inf) / 0.025).softmax(1)
    return 0.75 * soft + 0.25 * F.one_hot(labels, scores.size(1)).float()


def agreement(prediction, labels, kinds, scores, prior):
    result = {}
    for group, name in [(None, "all"), (1, "attack"), (2, "block")]:
        select = kinds == group if group else torch.ones_like(labels, dtype=torch.bool)
        changed = select & (prior != labels)
        if not select.any():
            continue
        right = prediction == labels
        regret = scores[torch.arange(len(labels)), labels] - scores[torch.arange(len(labels)), prediction]
        result[name] = {
            "menus": int(select.sum()), "agreement": float(right[select].float().mean()),
            "expert_overrides": int(changed.sum()), "recovered": int(right[changed].sum()),
            "lost": int((select & ~changed & ~right).sum()),
            "mean_score_gap": float(regret[select].mean()),
        }
    return result


def block_examples(samples):
    # Match the native preview. Column 21 now flags the predicted prior,
    # never the search winner. Do not change the recorded plan observations.
    out = []
    for rows, chosen, kind, scores, prior in samples:
        if kind != 2:
            continue
        features = [r[:21] + [float(i == prior)] + r[22:] for i, r in enumerate(rows)]
        out.append((features, chosen, kind, scores, prior))
    if not out:
        raise ValueError("need block responses in both game splits")
    return out


def fit(data, policy, epochs, device, *, hard_labels=False, opponent=False):
    torch.manual_seed(7)
    torch.set_num_threads(1)
    training, held_out, seeds = read_games(data)
    if opponent:
        training, held_out = block_examples(training), block_examples(held_out)
    model = train.make_model(None, FEATURES)
    if "plans" in policy:
        state = policy["plans"]
        if state["schema"] != SCHEMA:
            raise ValueError("incompatible plan model")
        model.load_state_dict({"0.weight": torch.tensor(state["input"]),
                               "0.bias": torch.tensor(state["bias"]),
                               "2.weight": torch.tensor([state["output"]])})
    model.to(device)
    x, mask, labels, _, scores, _ = tensors(training, device)
    expected = (F.one_hot(labels, mask.size(1)).float() if hard_labels
                else targets(scores, mask, labels))
    optimizer = torch.optim.AdamW(model.parameters(), lr=0.005)
    for _ in range(epochs):
        for ids in torch.randperm(len(training)).split(128):
            ids = ids.to(device)
            logits = train.logits(model, x[ids], mask[ids])
            # Replace log(0) on padding before multiplying by its zero mass.
            logp = F.log_softmax(logits, dim=1).masked_fill(~mask[ids], 0.)
            loss = -(expected[ids] * logp).sum(1).mean()
            optimizer.zero_grad(set_to_none=True)
            loss.backward()
            optimizer.step()
    model = model.cpu().eval()
    x, mask, labels, kinds, scores, prior = tensors(held_out, "cpu")
    with torch.no_grad():
        prediction = train.logits(model, x, mask).argmax(1)
    report = {
        "training_games": sum(s % 5 != 0 for s in seeds),
        "validation_games": sum(s % 5 == 0 for s in seeds),
        "training_menus": len(training), "validation_menus": len(held_out),
        "epochs": epochs, "device": device, "seed": 7, "hard_labels": hard_labels,
        "initial": agreement(prior, labels, kinds, scores, prior),
        "final": agreement(prediction, labels, kinds, scores, prior),
    }
    probes = x[mask]
    return train.export_weights(model, probes[::max(1, len(probes)//16)][:16],
                                OPPONENT if opponent else SCHEMA, report)
