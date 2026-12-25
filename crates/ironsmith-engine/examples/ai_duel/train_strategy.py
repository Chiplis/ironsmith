"""Jointly fit public board value, card priority and attack ranking from native games."""

import argparse
from collections import Counter, defaultdict
from copy import deepcopy
import json
from pathlib import Path

import torch
from torch.nn import functional as F

from train_combat import ATTACK, BOARD, export, warm
from train_catalog import score, verified

CARD = "ironsmith-card-priority-v1"
STEPS = (12, 36, 72)


def load_games(paths):
    for path in paths:
        with path.open() as src:
            for line in src:
                yield json.loads(line)


def prepare(data, games):
    decks = data["decks"]
    groups = defaultdict(dict)
    formats = defaultdict(list)
    for i, d in enumerate(decks):
        if d["split"] == "train":
            formats[d["format"]].append(i)
    # The final group of four lists in each format plays only within itself.
    # Keep those decks and every continuation together in the tuning split.
    tune = {i for ids in formats.values() for i in ids[-4:]}
    report = Counter()
    for g in games:
        key, probe = g["seed"], g["probe"]
        pair = g["pair"]
        if (
            g["seat"] != 2
            or probe in groups[key]
            or probe < 0
            or len(set(pair)) != 2
            or len(pair) != 2
            or any(
                i < 0 or i >= len(decks) or decks[i]["split"] != "train" for i in pair
            )
            or len({decks[i]["format"] for i in pair}) != 1
            or len({i in tune for i in pair}) != 1
        ):
            raise ValueError("duplicate, mixed split or non-training example")
        if not g["error"] and (
            g.get("strategy") != 1 or g["winner"] not in (0, 1, None)
        ):
            raise ValueError("expected native strategy trace")
        groups[key][probe] = g
        report["attempts"] += 1
        report["errors"] += int(bool(g["error"]))
    records = []
    counts = defaultdict(Counter)
    for seed, group in sorted(groups.items()):
        if 0 not in group:
            raise ValueError("orphan continuation")
        base = group[0]
        if base["error"]:
            continue
        if any(m["alt"] for m in base["menus"]):
            raise ValueError("altered self-play baseline")
        i = base["pair"][0]
        fmt = decks[i]["format"]
        count = counts[fmt]
        count["deals"] += 1
        examples = []
        for probe, other in sorted(group.items()):
            if not probe or other["error"]:
                continue
            if not verified(base, other):
                raise ValueError(f"decision prefix mismatch {seed}/{probe}")
            m = base["menus"][probe - 1]
            if m["kind"] not in ("priority", "attack") or m["p"] not in (0, 1):
                raise ValueError("unknown strategic action")
            t = m["turn"]
            if [x for x in base["boards"] if x[0] < t] != [
                x for x in other["boards"] if x[0] < t
            ] or sum(a["alt"] for a in other["menus"]) != 1:
                raise ValueError("changed board prefix or multiple interventions")
            count[m["kind"]] += 1
            count["changed_winner"] += int(other["winner"] != base["winner"])
            examples.append((m, other))
        records.append((i in tune, base, examples))
    report["deals"] = len(records)
    return records, dict(report, formats=counts)


def tensor(data):
    t = torch.tensor(data, dtype=torch.float32)
    if not torch.isfinite(t).all():
        raise ValueError("nonfinite features")
    # All targets and sample weights already lie in [-1,1]. Cap extreme
    # normalized stats, such as a repeatedly doubled creature's toughness.
    return t.clamp(-6.0, 6.0)


def target(winner, p):
    return 0.5 if winner is None else float(winner == p)


def tensors(records):
    boards = []
    decisions = defaultdict(list)
    for _, base, pairs in records:
        # A continuation shares its prefix with its parent. Only use unique
        # post-intervention states and downweight long control games.
        for first, g in [(0, base)] + [(m["turn"], b) for m, b in pairs]:
            states = [
                (p, x)
                for turn, p, x in g["boards"]
                if turn >= first and (not first or turn > first)
            ]
            for p, x in states:
                if len(x) != 44 or p not in (0, 1):
                    raise ValueError("bad board")
                boards.append((x, target(g["winner"], p), 1 / max(8, len(states))))
        for m, alt in pairs:
            # Compare future states at matched turn boundaries. If combat
            # has ended the game, only the outcome and material are used.
            future = []
            for g in [base, alt]:
                future.append(
                    {
                        t: (p, x)
                        for t, p, x in g["boards"]
                        if m["turn"] < t <= m["turn"] + 2
                    }
                )
            after = []
            for t in sorted(future[0].keys() & future[1].keys()):
                after.append(
                    [
                        (future[j][t][1], 1 if future[j][t][0] == m["p"] else -1)
                        for j in range(2)
                    ]
                )
            while len(after) < 2:
                after.append([([0.0] * 44, 0)] * 2)
            decisions[m["kind"]].append(
                (m["rows"], score(base, alt, m), after, m.get("projected"))
            )
    x, y, w = map(tensor, zip(*boards))
    result = {"boards": (x, y, w / w.sum())}
    for kind in ["priority", "attack"]:
        if not decisions[kind]:
            raise ValueError("empty decision family")
        rows, deltas, future, projected = zip(*decisions[kind])
        actor = tensor(rows)
        if actor.ndim != 3 or actor.shape[1] != 2:
            raise ValueError("expected paired actions")
        result[kind] = (
            actor,
            tensor(deltas),
            tensor([[[x for x, s in pair] for pair in turns] for turns in future]),
            tensor([[[s for x, s in pair] for pair in turns] for turns in future]),
            tensor(projected)[:, :, :44] if kind == "attack" else None,
        )
    return result


def models(old):
    card = old["card_priority"]
    return dict(
        priority=warm(card, CARD, 28 + len(card["columns"]), 28 + len(card["columns"])),
        value=warm(old["combat"]["evaluator"], BOARD, 44, 44),
        attack=warm(old["combat"]["planner"], ATTACK, 69, 69),
    )


def margin(net, batch, kind):
    x, _, _, _, post = batch[kind]
    if kind == "priority":
        logits = net[kind](x).squeeze(-1) / 5.0
    else:
        logits = net[kind](x).squeeze(-1) / 4.0 + net["value"](post).squeeze(-1)
    return logits[:, 1] - logits[:, 0]


@torch.no_grad()
def advantage(value, datum):
    _, delta, after, side, _ = datum
    # Convert each future value to the decision maker's perspective. Keep
    # gradients out of the label, so the critic cannot move its own targets.
    future = (value(after).squeeze(-1).sigmoid() - 0.5) * side
    change = (future[:, :, 1] - future[:, :, 0]).sum(1) / (side[:, :, 0] != 0).sum(
        1
    ).clamp(min=1)
    return torch.where(
        delta.abs() >= 0.5, delta, (delta + 0.65 * change).clamp(-0.45, 0.45)
    )


@torch.no_grad()
def measure(net, batch):
    x, y, w = batch["boards"]
    logits = net["value"](x).flatten()
    report = dict(
        boards=len(x),
        board_log_loss=float(
            (F.binary_cross_entropy_with_logits(logits, y, reduction="none") * w).sum()
        ),
        board_brier=float(((logits.sigmoid() - y).square() * w).sum()),
    )
    for kind in ["priority", "attack"]:
        diff = margin(net, batch, kind)
        label = batch[kind][1]
        signal = label != 0
        winning = label.abs() >= 0.5
        correct = (diff > 0) == (label > 0)
        report[kind] = dict(
            pairs=len(label),
            directional=int(signal.sum()),
            correct=int((correct & signal).sum()),
            outcome_changes=int(winning.sum()),
            outcome_correct=int((winning & correct).sum()),
            ranking_loss=float(
                (F.softplus(-diff * label.sign()) * label.abs()).sum()
                / label.abs().sum().clamp(min=1)
            ),
        )
    return report


def fit(old, batch, epochs, validation=None):
    net = models(old)
    opt = torch.optim.AdamW(
        [
            dict(params=module.parameters(), lr=rate)
            for module, rate in [
                (net["value"], 0.003),
                (net["priority"], 0.0015),
                (net["attack"], 0.002),
            ]
        ],
        weight_decay=0.012,
    )
    report = {}
    if validation is not None:
        report[0] = measure(net, validation)
    x, y, w = batch["boards"]
    initial = {k: margin(net, batch, k).detach() for k in ["priority", "attack"]}
    for epoch in range(1, epochs + 1):
        # One optimizer step covers both actors and the shared board model.
        loss = (
            F.binary_cross_entropy_with_logits(
                net["value"](x).flatten(), y, reduction="none"
            )
            * w
        ).sum()
        for k in initial:
            delta = advantage(net["value"], batch[k])
            z = margin(net, batch, k)
            weight = delta.abs()
            pair = (F.softplus(-z * delta.sign()) * weight).sum() / weight.sum().clamp(
                min=1
            )
            anchor = F.smooth_l1_loss(z, initial[k])
            loss = loss + 0.22 * pair + 0.13 * anchor
        opt.zero_grad(set_to_none=True)
        loss.backward()
        torch.nn.utils.clip_grad_norm_(
            [p for n in net.values() for p in n.parameters()], 2.0
        )
        opt.step()
        if validation is not None and epoch in STEPS:
            report[epoch] = measure(net, validation)
    return net, report


def build(data, games, old):
    torch.manual_seed(160)
    torch.set_num_threads(1)
    records, report = prepare(data, games)
    train = tensors([r for r in records if not r[0]])
    valid = tensors([r for r in records if r[0]])
    _, curve = fit(old, train, max(STEPS), valid)

    def objective(epoch):
        e = curve[epoch]
        return e["board_log_loss"] + 0.22 * (
            e["priority"]["ranking_loss"] + e["attack"]["ranking_loss"]
        )

    epoch = min(STEPS, key=objective)
    del train, valid
    full = tensors(records)
    net, _ = fit(old, full, epoch)
    report.update(
        epochs=epoch,
        seed=160,
        tuning_deals=sum(r[0] for r in records),
        validation=curve,
        fit=measure(net, full),
    )
    return export_pilot(old, net, full, epoch, report)


def export_pilot(old, net, full, epoch, report):
    """Replace only the three fitted heads in an existing pilot."""
    out = deepcopy(old)
    out["card_priority"].update(
        export(net["priority"], full["priority"][0][:, 0], CARD, {"epochs": epoch})
    )
    out["combat"]["planner"] = export(
        net["attack"], full["attack"][0][:, 0], ATTACK, {"epochs": epoch}
    )
    out["combat"]["evaluator"] = export(
        net["value"], full["boards"][0], BOARD, {"epochs": epoch}
    )
    for head in [
        out["card_priority"],
        out["combat"]["planner"],
        out["combat"]["evaluator"],
    ]:
        head["input_limit"] = 6
    out["combat"]["joint_value"] = "catalog-v1"
    out["strategy_training"] = report
    return out


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    for k in ["decks", "predecessor", "output"]:
        cli.add_argument(k, type=Path)
    cli.add_argument("traces", nargs="+", type=Path)
    args = cli.parse_args()
    model = build(
        json.loads(args.decks.read_text()),
        load_games(args.traces),
        json.loads(args.predecessor.read_text()),
    )
    with args.output.open("x") as f:
        json.dump(model, f, allow_nan=False, separators=(",", ":"))
    print(json.dumps(model["strategy_training"]))
