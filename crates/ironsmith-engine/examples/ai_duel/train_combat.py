"""Learn a keyword-aware evaluator and distill its attack preferences."""
import argparse
from collections import Counter
import json
import math
from pathlib import Path

import torch
from torch.nn import functional as F

import train
import train_plans
import train_value

DATA = "ironsmith-combat-selfplay-v1"
BOARD = "ironsmith-keyword-board-v1"
ATTACK = "ironsmith-keyword-attack-v1"


def vector(x, n):
    return len(x) == n and all(math.isfinite(k) for k in x)


def read_games(path):
    games = {}
    with path.open() as f:
        for line in f:
            g = json.loads(line)
            seed = g["seed"]
            if (g["schema"] != DATA or type(seed) is not int or seed < 0 or seed in games
                    or g["winner"] not in (0, 1, None) or not g["boards"]
                    or any(p not in (0, 1) or not vector(x, 44) for p, x in g["boards"])):
                raise ValueError(f"invalid or repeated combat game {seed}")
            for menu in g["menus"]:
                prior, rows, after = menu["prior"], menu["rows"], menu["outcomes"]
                if (not 2 <= len(rows) == len(after) <= 12 or not 0 <= prior < len(rows)
                        or any(not vector(row, 69) or row[-1] != float(i == prior)
                               for i, row in enumerate(rows))
                        or any(not vector(x, 44) or terminal not in (None, 0, 0.5, 1)
                               for x, terminal in after)):
                    raise ValueError(f"invalid attack preview for {seed}")
            games[seed] = g
    # All board snapshots and all branches of a decision stay together.
    groups = [[games[k] for k in sorted(games) if (k % 5 == 0) == held]
              for held in (False, True)]
    if any(not any(g["menus"] for g in group) for group in groups):
        raise ValueError("need train and validation games with attack decisions")
    return groups


def warm(state, schema, old, size):
    if state["schema"] != schema:
        raise ValueError(f"expected {schema}")
    net = train.make_model(None, size)
    w = torch.tensor(state["input"], dtype=torch.float32)
    if w.shape != (train.WIDTH, old):
        raise ValueError("wrong checkpoint dimensions")
    net.load_state_dict({"0.weight": F.pad(w, (0, size - old)),
                         "0.bias": torch.tensor(state["bias"]),
                         "2.weight": torch.tensor([state["output"]])})
    return net


def boards(games):
    return train_value.tensors([(x, 0.5 if g["winner"] is None else float(p == g["winner"]))
                                for g in games for p, x in g["boards"]], "cpu")


def export(net, inputs, name, report):
    return train.export_weights(net, inputs[::max(1, len(inputs) // 20)][:20], name, report)


def fit_value(initial, training, held, epochs):
    x, y = boards(training)
    valid, targets = boards(held)
    net = warm(initial, train_value.VALUE_SCHEMA, 20, 44)
    with torch.no_grad():
        previous = train_value.metrics(net(valid).flatten(), targets)
    opt = torch.optim.AdamW(net.parameters(), lr=0.002)
    for _ in range(epochs):
        for idx in torch.randperm(len(x)).split(128):
            loss = F.binary_cross_entropy_with_logits(net(x[idx]).flatten(), y[idx])
            opt.zero_grad(set_to_none=True)
            loss.backward()
            opt.step()
    net.eval()
    with torch.no_grad():
        final = train_value.metrics(net(valid).flatten(), targets)
    report = dict(training_boards=len(x), validation_boards=len(valid), epochs=epochs,
                  previous=previous, final=final)
    return net, export(net, valid, BOARD, report)


@torch.no_grad()
def label(value, games):
    # Only real, completed games supervise the board evaluator. The preview
    # boards supply value targets for the attack head, never outcome labels.
    menus = [m for g in games for m in g["menus"]]
    after = torch.tensor([x for m in menus for x, _ in m["outcomes"]], dtype=torch.float32)
    predicted = iter(value(after).flatten().sigmoid().tolist())
    samples = []
    for menu in menus:
        prior = menu["prior"]
        scores = []
        for i, (_, terminal) in enumerate(menu["outcomes"]):
            p = next(predicted)
            if terminal is not None:
                p = {0: -1., 0.5: 0.5, 1: 2.}[terminal]
            scores.append(p + 0.03 * (i == prior))
        winner = max(range(len(scores)), key=scores.__getitem__)
        samples.append((menu["rows"], winner, 1, scores, prior))
    return train_plans.tensors(samples, "cpu")


def fit_attack(initial, value, training, held, epochs):
    net = warm(initial, train_plans.SCHEMA, 32, 69)
    x, mask, labels, _, scores, _ = label(value, training)
    desired = train_plans.targets(scores, mask, labels)
    opt = torch.optim.AdamW(net.parameters(), lr=0.004)
    for _ in range(epochs):
        for idx in torch.randperm(len(x)).split(128):
            z = train.logits(net, x[idx], mask[idx])
            logp = F.log_softmax(z, dim=1).masked_fill(~mask[idx], 0.)
            loss = -(desired[idx] * logp).sum(1).mean()
            opt.zero_grad(set_to_none=True)
            loss.backward()
            opt.step()
    net.eval()
    valid, legal, best, kinds, scores, prior = label(value, held)
    with torch.no_grad():
        prediction = train.logits(net, valid, legal).argmax(1)
    def metrics(pick):
        return train_plans.agreement(pick, best, kinds, scores, prior)["attack"]
    report = dict(training_menus=len(x), validation_menus=len(valid), epochs=epochs,
                  previous=metrics(prior), final=metrics(prediction))
    # One menu can exercise more than one mechanic. These are diagnostic
    # slices of validation, never independent training examples.
    report["by_keyword"] = {}
    for i, keyword in enumerate(("first_strike", "double_strike", "menace", "indestructible"), 39):
        selected = (valid[:, :, i] > 0).any(dim=1)
        if not selected.any():
            continue
        def subset(pick):
            return train_plans.agreement(pick[selected], best[selected], kinds[selected],
                                         scores[selected], prior[selected])["attack"]
        report["by_keyword"][keyword] = dict(previous=subset(prior), final=subset(prediction))
    return export(net, valid[legal], ATTACK, report)


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("games", type=Path)
    ap.add_argument("policy", type=Path, help="v7 standalone")
    ap.add_argument("initial", type=Path, help="previous value bundle")
    ap.add_argument("output", type=Path)
    ap.add_argument("--value-epochs", type=int, default=16)
    ap.add_argument("--attack-epochs", type=int, default=32)
    args = ap.parse_args()
    if min(args.value_epochs, args.attack_epochs) <= 0:
        ap.error("expected positive epoch counts")
    torch.set_num_threads(1)
    torch.manual_seed(81)
    policy = json.loads(args.policy.read_text())
    initial = json.loads(args.initial.read_text())
    if (policy["schema"] != train.SPELL_SCHEMA or "combat" in policy or "mechanics" not in policy
            or "plans" not in policy or initial["schema"] != train_value.BUNDLE):
        ap.error("expected v7 standalone policy and previous value bundle")
    training, held = read_games(args.games)
    net, evaluator = fit_value(initial["value"], training, held, args.value_epochs)
    planner = fit_attack(policy["plans"], net, training, held, args.attack_epochs)
    games = training + held
    report = dict(training_games=len(training), validation_games=len(held),
                  advanced_games=sum(g["advanced"] for g in games),
                  branches=sum(len(m["rows"]) for g in games for m in g["menus"]),
                  events=sum((Counter(e) for g in games for e in g["events"]), Counter()),
                  value=evaluator["training"], attack=planner["training"])
    args.output.mkdir(parents=True, exist_ok=False)
    for mode in ("fast", "search"):
        combat = dict(evaluator=evaluator, planner=planner, lookahead=mode == "search")
        out = {**policy, "combat": combat}
        (args.output / f"{mode}.json").write_text(json.dumps(out, allow_nan=False) + "\n")
    print(json.dumps(report, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
