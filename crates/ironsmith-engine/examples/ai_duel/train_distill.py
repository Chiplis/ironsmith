"""Distill v8 attack search into a fast scorer of predicted combat outcomes."""
import argparse
import json
from pathlib import Path

import torch
from torch.nn import functional as F

import train
import train_combat as combat
import train_plans

STUDENT = "ironsmith-projected-value-v1"


def merge(games, path):
    """Attach fast observations from a deterministic replay of legacy logs."""
    pending = {g["seed"]: g for g in games if not g.get("extended")}
    with path.open() as stream:
        for line in stream:
            replay = json.loads(line)
            original = pending.pop(replay["seed"], None)
            if (not original or replay["schema"] != "ironsmith-observations-v1"
                    or replay["extended"] or any(original[k] != replay[k]
                    for k in ("advanced", "winner", "boards", "events"))):
                raise ValueError(f"mismatched or duplicate replay {replay['seed']}")
            for menu, observed in zip(original["menus"], replay["menus"], strict=True):
                if any(menu[k] != observed[k] for k in ("prior", "rows")):
                    raise ValueError(f"attack options changed for {replay['seed']}")
                menu["estimates"] = observed["estimates"]
    if pending:
        raise ValueError("incomplete observation log")


@torch.no_grad()
def label(teacher, games, *, direct=False):
    # The stored rows contain the v7 prior. Search instead protects the
    # preference of v8-fast. Recompute this before assigning the 0.03 bonus.
    planner = combat.warm(teacher["planner"], combat.ATTACK, 69, 69)
    value = combat.warm(teacher["evaluator"], combat.BOARD, 44, 44)
    menus = [m for g in games for m in g["menus"]]
    raw = torch.tensor([r for m in menus for r in m["rows"]], dtype=torch.float32)
    boards = torch.tensor([b for m in menus for b, _ in m["outcomes"]], dtype=torch.float32)
    preferences = planner(raw).flatten()
    probabilities = value(boards).flatten().sigmoid()
    samples = []
    start = 0
    for menu in menus:
        rows = menu["rows" if direct else "estimates"]
        if not direct and (len(rows) != len(menu["rows"]) or any(not combat.vector(r, 45)
                or r[44] != float(r[10] < 0.025) for r in rows)):
            raise ValueError("invalid student inputs")
        end = start + len(rows)
        prior = int(preferences[start:end].argmax())
        scores = probabilities[start:end].clone()
        for i, (_, terminal) in enumerate(menu["outcomes"]):
            if terminal is not None:
                scores[i] = {1: 2., 0: -1., 0.5: 0.5}[terminal]
        scores[prior] += 0.03
        samples.append((rows, int(scores.argmax()), 1, scores.tolist(), prior))
        start = end
    return train_plans.tensors(samples, "cpu")


def predict(net, x, mask, prior):
    # Mirror CombatModel's public estimate, including lethal and stable ties.
    prob = net(x[:, :, :44]).squeeze(-1).sigmoid()
    p = torch.where(x[:, :, 44].bool(), 2., prob)
    score = p + 0.03 * F.one_hot(prior, mask.size(1))
    return score.masked_fill(~mask, -torch.inf)


def fit(teacher, training, held, epochs):
    if teacher.get("lookahead") is not True or "student" in teacher:
        raise ValueError("expected v8 search checkpoint")
    net = combat.warm(teacher["evaluator"], combat.BOARD, 44, 44)
    x, legal, labels, _, scores, base = label(teacher, training)
    # Match the teacher's distribution over close alternatives. Ground the
    # scores in its absolute estimates as well as relative preferences.
    desired = (scores.masked_fill(~legal, -torch.inf) / 0.025).softmax(1)
    valid, mask, best, kinds, target, prior = label(teacher, held)
    with torch.no_grad():
        initial = predict(net, valid, mask, prior).argmax(1)
    opt = torch.optim.AdamW(net.parameters(), lr=0.0006)
    for _ in range(epochs):
        for idx in torch.randperm(len(x)).split(128):
            m = legal[idx]
            z = predict(net, x[idx], m, base[idx])
            logp = F.log_softmax(z / 0.025, dim=1).masked_fill(~m, 0.)
            ranking = -(desired[idx] * logp).sum(1)
            error = F.smooth_l1_loss(z[m], scores[idx][m], beta=0.03)
            loss = ranking.mean() + 6. * error
            opt.zero_grad(set_to_none=True)
            loss.backward()
            opt.step()
    with torch.no_grad():
        chosen = predict(net, valid, mask, prior).argmax(1)
    def metrics(pick, sel):
        return train_plans.agreement(pick[sel], best[sel], kinds[sel],
                                     target[sel], prior[sel])["attack"]
    def compare(sel):
        return dict(previous=metrics(prior, sel), projection=metrics(initial, sel),
                    final=metrics(chosen, sel))
    report = dict(training_games=len(training), validation_games=len(held),
                  training_menus=len(labels), validation_menus=len(best), epochs=epochs,
                  training_branches=int(legal.sum()), validation_branches=int(mask.sum()),
                  **compare(slice(None)))
    for name in ("advanced", "extended", "legacy"):
        select = torch.tensor([name == ("extended" if g.get("extended") else
                              "advanced" if g["advanced"] else "legacy")
                              for g in held for _ in g["menus"]])
        if select.any():
            report[name] = compare(select)
    return combat.export(net, valid[mask][:, :44], STUDENT, report)


def fit_direct(teacher, training, held, epochs):
    """Control with exactly v8 fast's inputs and inference cost."""
    net = combat.warm(teacher["planner"], combat.ATTACK, 69, 69)
    x, legal, labels, _, scores, _ = label(teacher, training, direct=True)
    desired = train_plans.targets(scores, legal, labels)
    opt = torch.optim.AdamW(net.parameters(), lr=0.002)
    for _ in range(epochs):
        for idx in torch.randperm(len(x)).split(128):
            z = train.logits(net, x[idx], legal[idx])
            logp = F.log_softmax(z, dim=1).masked_fill(~legal[idx], 0.)
            loss = -(desired[idx] * logp).sum(1).mean()
            opt.zero_grad(set_to_none=True)
            loss.backward()
            opt.step()
    valid, mask, best, kinds, target, prior = label(teacher, held, direct=True)
    with torch.no_grad():
        chosen = train.logits(net, valid, mask).argmax(1)
    def metrics(pick):
        return train_plans.agreement(pick, best, kinds, target, prior)["attack"]
    report = dict(training_menus=len(x), validation_menus=len(best), epochs=epochs,
                  previous=metrics(prior), final=metrics(chosen), by_keyword={})
    return combat.export(net, valid[mask], combat.ATTACK, report)


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("games", type=Path)
    ap.add_argument("teacher", type=Path)
    ap.add_argument("output", type=Path)
    ap.add_argument("--observations", type=Path, help="replay of original v8 games")
    ap.add_argument("--direct", type=Path, help="also train a planner with only v8 fast inputs")
    ap.add_argument("--epochs", type=int, default=8)
    args = ap.parse_args()
    if args.epochs < 1:
        ap.error("expected positive epochs")
    torch.set_num_threads(1)
    torch.manual_seed(91)
    policy = json.loads(args.teacher.read_text())
    training, held = combat.read_games(args.games)
    if args.observations:
        merge(training + held, args.observations)
    head = policy["combat"]
    student = fit(head, training, held, args.epochs)
    if args.direct:
        if args.direct.resolve() == args.output.resolve():
            ap.error("use separate files for the two checkpoints")
        torch.manual_seed(91)
        planner = fit_direct(head, training, held, args.epochs)
        direct = {**policy, "combat": dict(head, lookahead=False, planner=planner)}
        args.direct.write_text(json.dumps(direct, allow_nan=False) + "\n")
    head.update(lookahead=False, student=student)
    args.output.write_text(json.dumps(policy, allow_nan=False) + "\n")
    print(json.dumps(student["training"], indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
