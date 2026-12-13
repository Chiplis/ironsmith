"""Learn mana timing and attack exposure from interactive duel self-play."""
import argparse
import json
from pathlib import Path

import torch
from torch.nn import functional as F

import train
import train_combat
import train_distill

DATA = "ironsmith-interactive-training-v1"
MANA = "ironsmith-reserve-v1"
RISK = "ironsmith-exposure-v1"


def read_games(path):
    """Hold out entire deals, including every hypothetical hand on that deal."""
    games = {}
    with path.open() as f:
        for line in f:
            g = json.loads(line)
            seed = g["seed"]
            if (g["schema"] != DATA or type(seed) is not int or seed < 0 or seed in games
                    or g["winner"] not in (None, 0, 1) or len(g["starting_decks"]) != 2
                    or any(sum(d.values()) != 40 or any(type(n) is not int or n < 1
                           for n in d.values()) for d in g["starting_decks"])
                    or any(p not in (0, 1) or not train_combat.vector(row, 44)
                           for p, row in g["boards"])):
                raise ValueError(f"invalid or repeated game {seed}")
            last = -1
            for m in g["lessons"]:
                i, p = m["next"], m["seat"]
                if (type(i) is not int or not last < i <= len(g["boards"]) or p not in (0, 1)
                        or (i < len(g["boards"]) and g["boards"][i][0] != p)
                        or not train_combat.vector(m["risk"], 56) or not 0 <= m["risk"][55] <= 1.000001
                        or not m["reserve"]
                        or any(not train_combat.vector(row, 22) or not -1 <= delta <= 1
                               for row, delta in m["reserve"])):
                    raise ValueError(f"invalid combat sample for {seed}")
                last = i
            games[seed] = g
    splits = [[g for k, g in sorted(games.items()) if (k % 5 == 0) == held]
              for held in (False, True)]
    if any(not any(g["lessons"] for g in split) for split in splits):
        raise ValueError("need interactive decisions in both game splits")
    return splits


@torch.no_grad()
def tensors(games, frozen):
    reserves, risk, boards, results, terminal = [], [], [], [], []
    for g in games:
        for m in g["lessons"]:
            reserves.extend(m["reserve"])
            risk.append(m["risk"])
            i = m["next"]
            done = i == len(g["boards"])
            terminal.append(done)
            boards.append([0.] * 44 if done else g["boards"][i][1])
            results.append(0.5 if g["winner"] is None else float(m["seat"] == g["winner"]))
    inputs, gains = zip(*reserves)
    # Use the engine's actual postcombat board to supervise the selected
    # declaration. Neither that snapshot nor its result enters the inputs.
    end = torch.tensor(results)
    post = frozen(torch.tensor(boards, dtype=torch.float32)).flatten().sigmoid()
    achieved = torch.where(torch.tensor(terminal), end, post)
    return ((torch.tensor(inputs, dtype=torch.float32), torch.tensor(gains, dtype=torch.float32)),
            (torch.tensor(risk, dtype=torch.float32), 0.7 * achieved + 0.3 * end, end, achieved))


def fit_mana(training, held, epochs):
    net = train.make_model(None, 22)
    x, y = training
    # A bluff that changes the line is rare. Reweight those opportunities
    # so a uniform decision to tap out isn't the only signal.
    w = torch.where((x[:, 17] > 0) & (y.abs() > 0.005), 4., 1.)
    opt = torch.optim.AdamW(net.parameters(), lr=0.005)
    for _ in range(epochs):
        for idx in torch.randperm(len(x)).split(96):
            pred = net(x[idx]).flatten()
            loss = (w[idx] * F.smooth_l1_loss(pred, 20 * y[idx], reduction="none")).mean()
            opt.zero_grad(set_to_none=True)
            loss.backward()
            opt.step()
    valid, actual = held
    with torch.no_grad():
        score = net(valid).flatten() / 20.
    report = dict(training=len(x), held=len(valid), epochs=epochs)
    for name, select in (("attack", valid[:, 0] > 0), ("defense", (valid[:, 0] == 0) &
                         (valid[:, 17] == 0)), ("bluff", valid[:, 17] > 0)):
        if not select.any():
            continue
        label, pred = actual[select], score[select]
        report[name] = dict(n=len(pred), positive=int((label > 0.005).sum()),
                            zero_mae=float(label.abs().mean()), mae=float((pred-label).abs().mean()),
                            zero_mse=float(label.square().mean()), mse=float((pred-label).square().mean()),
                            predicted_positive=int((pred > 0.005).sum()),
                            true_positive=int(((pred > 0.005) & (label > 0.005)).sum()),
                            mean_if_selected=(float(label[pred > 0.005].mean())
                                              if (pred > 0.005).any() else None))
    return train_combat.export(net, valid, MANA, report)


def fit_exposure(initial, training, held, epochs):
    net = train_combat.warm(initial, train_distill.STUDENT, 44, 56)
    x, y, _, _ = training
    opt = torch.optim.AdamW(net.parameters(), lr=0.002)
    for _ in range(epochs):
        for idx in torch.randperm(len(x)).split(64):
            loss = F.binary_cross_entropy_with_logits(net(x[idx]).flatten(), y[idx])
            opt.zero_grad(set_to_none=True)
            loss.backward()
            opt.step()
    valid, _, end, achieved = held
    with torch.no_grad():
        initial_score = valid[:, 55]
        # Match the runtime's blended attack estimate and lethal override.
        score = torch.where(initial_score >= 1, initial_score,
                            0.5 * (initial_score + net(valid).flatten().sigmoid()))
    report = dict(training=len(x), held=len(valid), epochs=epochs)
    for name, select in (("all", torch.ones(len(valid), dtype=torch.bool)), ("removal_available", valid[:, 45] > 0)):
        if not select.any():
            continue
        def errors(p):
            return dict(outcome_brier=float((p[select]-end[select]).square().mean()),
                        postcombat_mae=float((p[select]-achieved[select]).abs().mean()))
        report[name] = dict(n=int(select.sum()), v10=errors(initial_score), v11=errors(score))
    return train_combat.export(net, valid, RISK, report)


def fit(policy, games, epochs=24):
    head = policy["combat"]
    if (head.get("interaction") != "open-lists-v1" or head.get("lookahead") is not False
            or "timing" in head or epochs < 1):
        raise ValueError("expected v10 and a positive epoch count")
    torch.set_num_threads(1)
    torch.manual_seed(111)
    initial = head["student"]
    frozen = train_combat.warm(initial, train_distill.STUDENT, 44, 44)
    (a, b), (c, d) = [tensors(split, frozen) for split in games]
    mana = fit_mana(a, c, epochs)
    exposure = fit_exposure(initial, b, d, max(1, epochs // 3))
    report = dict(training_games=len(games[0]), validation_games=len(games[1]),
                  mana=mana["training"], exposure=exposure["training"])
    return {**policy, "combat": {**head, "timing": dict(mana=mana, exposure=exposure)}}, report


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("games", type=Path)
    ap.add_argument("v10", type=Path)
    ap.add_argument("output", type=Path)
    ap.add_argument("--epochs", type=int, default=24)
    args = ap.parse_args()
    if args.output.resolve() in (args.games.resolve(), args.v10.resolve()):
        ap.error("choose a separate output checkpoint")
    policy, report = fit(json.loads(args.v10.read_text()), read_games(args.games), args.epochs)
    args.output.write_text(json.dumps(policy, allow_nan=False) + "\n")
    print(json.dumps(report, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
