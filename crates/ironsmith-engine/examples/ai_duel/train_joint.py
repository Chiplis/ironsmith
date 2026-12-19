"""Fit a shared value, search policy, action value and next-turn transformer."""

import argparse
from collections import defaultdict
import copy
import json
from pathlib import Path
import random

import torch
from torch import nn
from torch.nn import functional as F
from train_roadmap import pack, distill
from train_transformer import Transformer, export, restore, data, assess


class Joint(Transformer):
    def __init__(self, baseline=None, relative=False):
        super().__init__()
        if baseline is not None:
            restore(self, baseline)
        self.relative = relative
        self.action = nn.Linear(92, 32)
        self.combine = nn.Linear(96, 32)
        self.policy = nn.Linear(32, 1)
        self.q = nn.Linear(32, 1)
        self.aux = nn.Linear(32, 4)

    def heads(self, h, actions):
        z = self.action(actions).tanh()
        ctx = h[:, None, :].expand_as(z)
        features = self.combine(torch.cat([ctx, z, ctx * z], -1)).relu()
        v = self.out(h)
        return (
            v.flatten(),
            self.policy(features).squeeze(-1),
            (v.detach() if self.relative else v) + self.q(features).squeeze(-1),
            self.aux(h),
        )


def future(g, turn, actor, view):
    # Same active seat at its first recorded main on a subsequent turn.
    # Do not treat terminal or truncated games as zero threat.
    for t, p, (x, _) in g["positions"]:
        if t > turn and p == actor:
            return [
                float(x[43] >= 0.2),
                float(x[44] >= 0.5),
                float(x[45] >= 1 / 6),
                float(x[0] < view[0][0]),
            ]
    return None


def roots(g):
    if g["probe"] != 0:
        raise ValueError("intervention")
    items = []
    for c in g["choices"]:
        if "retention" in c:
            continue
        x, t = c["view"]
        i = c["seat"]
        rows = c["rows"]
        m = len(rows)
        if (
            i not in (0, 1)
            or not 2 <= m <= 8
            or len(c["values"]) != m
            or not all(0 <= v <= 1 for v in c["values"])
            or len(x) != 48
            or not 2 <= len(t) <= 96
            or any(len(z) != 64 or (z[1] and z[6] != 1) for z in t)
            or any(z[15] != 1 for z in t[-2:])
            or any(
                len(r) != 160
                or r[92:140] != x
                or r[140:] != t[-1][16:26] + t[-2][16:26]
                for r in rows
            )
        ):
            raise ValueError("invalid or mismatched decision observation")
        policy, weight = distill(c, 24)
        target = 0.5 if g["winner"] is None else float(i == g["winner"])
        items.append(
            (
                c["view"],
                [r[:92] for r in rows],
                policy.tolist(),
                c["values"],
                weight,
                target,
                future(g, c["turn"], i, c["view"]),
            )
        )
    return items


def menus(items):
    pos, a, pi, q, w, y, aux = zip(*items)

    def pad(values):
        return nn.utils.rnn.pad_sequence(
            [torch.tensor(v, dtype=torch.float32) for v in values], batch_first=True
        )

    return (
        pack(pos),
        pad(a),
        pad(pi),
        pad(q),
        torch.tensor(w),
        torch.tensor(y),
        torch.tensor([v or [0.0] * 4 for v in aux]),
        torch.tensor([v is not None for v in aux]),
    )


def objectives(net, b):
    obs, a, pi, q, w, y, aux, known = b
    v, logits, est, forecasts = net.heads(net.representation(*obs), a)
    mask = pi > 0
    logp = logits.masked_fill(~mask, -1e9).log_softmax(1)
    ce = F.binary_cross_entropy_with_logits
    policy = -(pi * logp).sum(1)
    per_q = (ce(est, q, reduction="none") * mask).sum(1) / mask.sum(1)
    if net.relative:
        # Denoise visit counts with relative action values. Each root
        # contributes one term regardless of its number of legal siblings.
        better = (q / 0.08).masked_fill(~mask, -1e9).softmax(1)
        policy = -(logp * (0.75 * better + 0.25 * pi)).sum(1)
        diff = est[:, :, None] - est[:, None, :]
        truth = q[:, :, None] - q[:, None, :]
        valid = mask[:, :, None] & mask[:, None, :]
        valid = valid & ~torch.eye(mask.shape[1], device=mask.device, dtype=torch.bool)
        target = (truth / 0.08).sigmoid()
        pair = ce(diff / 0.32, target, reduction="none")
        per_q = 0.3 * per_q + 0.7 * (pair * valid).sum((1, 2)) / valid.sum((1, 2))
        w = (
            1.0
            + (
                q.masked_fill(~mask, -1).amax(1) - q.masked_fill(~mask, 2).amin(1)
            ).clamp(max=0.25)
            * 4.0
        )
    extra = ce(forecasts, aux, reduction="none").mean(1)
    return (
        ce(v, y),
        (policy * w).sum() / w.sum(),
        (per_q * w).sum() / w.sum(),
        (extra * known).sum() / known.sum().clamp_min(1),
    )


def read_roots(root, valid, held):
    out = [[], [], []]
    for f in sorted(root.glob("*.jsonl"), key=lambda p: int(p.stem)):
        k = int(f.stem)
        for line in f.read_text().splitlines():
            g = json.loads(line)
            out[2 if k in held else 1 if k in valid else 0].extend(roots(g))
    if not all(out):
        raise ValueError("missing decision split")
    return out


def groups(baseline, root, decks, valid, held):
    def assignment(folder):
        result = {}
        for f in folder.glob("*.jsonl"):
            pairs = {tuple(json.loads(l)["pair"]) for l in f.read_text().splitlines()}
            if len(pairs) != 1:
                raise ValueError("expected one matchup per file")
            result[int(f.stem)] = pairs.pop()
        return result

    assigned = assignment(root)
    if not set(valid + held).issubset(assigned):
        raise ValueError("missing held-out matchup")
    sets = data(root, decks, valid, held)
    if baseline:
        if assignment(baseline) != assigned:
            raise ValueError("replay matchup mismatch")
        old = data(baseline, decks, valid, held)
        # The old training split is useful for replay. Validation and test
        # snapshots never become training examples, even in a different run.
        if any({r[-1] for r in a} & {r[-1] for r in b} for a in sets for b in old):
            raise ValueError("overlapping seeds")
        for a, b in zip(sets, old):
            if {r[-2] for r in a} != {r[-2] for r in b}:
                raise ValueError("split drift")
        sets[0].extend(old[0])
    return sets, read_roots(root, valid, held)


@torch.no_grad()
def metrics(net, examples, items):
    net.eval()
    m = assess(net, examples)
    del m["per_game"]
    b = menus(items)
    obs, a, pi, q, w, y, aux, known = b
    v, logits, est, forecasts = net.heads(net.representation(*obs), a)
    mask = pi > 0
    pred = logits.masked_fill(~mask, -1e9).argmax(1)
    top = q.masked_fill(~mask, -1).max(1).values
    regret = lambda pick: float((top - q.gather(1, pick[:, None]).flatten()).mean())
    m.update(
        roots=len(items),
        forecast_count=int(known.sum()),
        policy_regret=regret(pred),
        first_regret=float((top - q[:, 0]).mean()),
        q_regret=regret(est.masked_fill(~mask, -1e9).argmax(1)),
        losses=[float(x) for x in objectives(net, b)],
    )
    return m


def objective(m, weights):
    v, p, q, a = m["losses"]
    return (
        weights[0] * (m["log_loss"] * 0.75 + v * 0.25)
        + weights[1] * p
        + weights[2] * q
        + weights[3] * a
    )


def counterfactuals(path, root, validation, held):
    # Align with the exact deck pair, not merely an integer split label.
    pairs = {
        int(f.stem): json.loads(f.read_text().splitlines()[0])["pair"]
        for f in root.glob("*.jsonl")
    }
    seen = set()
    out = [[], [], []]
    for e in json.loads(path.read_text()):
        k = e["k"]
        key = (e["seed"], e["probe"])
        x, t = e["obs"]
        if (
            pairs[k] != e["pair"]
            or key in seen
            or len(x) != 48
            or not 2 <= len(t) <= 96
            or any(len(z) != 64 or (z[1] and z[6] != 1) for z in t)
            or any(z[15] != 1 for z in t[-2:])
            or len(e["rows"]) != 2
            or any(len(r) != 92 for r in e["rows"])
            or not e["outcomes"]
            or any(
                len(r) != 2 or any(y not in (0, 1) for y in r) for r in e["outcomes"]
            )
        ):
            raise ValueError("invalid counterfactual")
        seen.add(key)
        out[2 if k in held else 1 if k in validation else 0].append(e)
    return out


def paired_loss(net, examples):
    obs = pack([e["obs"] for e in examples])
    rows = torch.tensor([e["rows"] for e in examples], dtype=torch.float32)
    _, p, q, _ = net.heads(net.representation(*obs), rows)
    y = torch.tensor(
        [[sum(col) / len(col) for col in zip(*e["outcomes"])] for e in examples]
    )
    # Keep absolute outcomes for calibration. For action ranking only
    # the within-deal difference counts. Identical winners have zero weight.
    margin = y[:, 1] - y[:, 0]

    def pref(logits):
        err = F.binary_cross_entropy_with_logits(
            logits[:, 1] - logits[:, 0], (margin > 0).float(), reduction="none"
        )
        return (margin.abs() * err).sum() / margin.abs().sum().clamp_min(1.0)

    return pref(p), 0.5 * pref(q / 0.32) + 0.5 * F.binary_cross_entropy_with_logits(
        q, y
    )


@torch.no_grad()
def paired_metrics(net, items):
    rows = torch.tensor([e["rows"] for e in items], dtype=torch.float32)
    obs = pack([e["obs"] for e in items])
    _, p, q, _ = net.heads(net.representation(*obs), rows)
    pred = p + q.sigmoid() / 0.08
    choices = pred.argmax(1).tolist()
    changed = [
        (pick, b - a)
        for e, pick in zip(items, choices)
        for a, b in e["outcomes"]
        if b != a
    ]
    return dict(
        decisions=len(items),
        decisive=len(changed),
        correct=sum(pick == int(diff > 0) for pick, diff in changed),
        gain=sum(pick and diff > 0 for pick, diff in changed),
        loss=sum(pick and diff < 0 for pick, diff in changed),
        control=sum(diff < 0 for _, diff in changed),
    )


def fit(net, examples, items, args, matched=None):
    rng = random.Random(args.seed)
    if args.human:
        import joint_human

        humans = joint_human.load(args.human, "FDN")
        human_rng = random.Random(args.seed + 1)
    train, valid, _ = examples
    roots, check, _ = items
    trunk = list(net.parameters())[:-10]
    opt = torch.optim.AdamW(
        [
            dict(params=trunk, lr=args.lr),
            dict(params=list(net.parameters())[-10:], lr=args.head_lr),
        ],
        weight_decay=0.02,
    )
    games = defaultdict(list)
    for view, y, _, idx, s in train:
        games[idx, s].append((view, y))
    games = list(games.values())
    best = float("inf")
    history = []
    for epoch in range(args.epochs):
        net.train()
        rng.shuffle(roots)
        for i in range(0, len(roots), 32):
            obs, labels = zip(*(rng.choice(rng.choice(games)) for _ in range(48)))
            anchor = F.binary_cross_entropy_with_logits(
                net(*pack(obs)), torch.tensor(labels)
            )
            v, p, q, a = objectives(net, menus(roots[i : i + 32]))
            if matched:
                bp, bq = paired_loss(
                    net, rng.sample(matched[0], min(32, len(matched[0])))
                )
                p = p + args.fork_weight * bp
                q = q + args.fork_weight * bq
            if args.human:
                p = p + args.human_weight * joint_human.loss(
                    net, human_rng.sample(humans, 64)
                )
            losses = (0.75 * anchor + 0.25 * v, p, q, a)
            loss = sum(l * w for l, w in zip(losses, args.weights))
            opt.zero_grad()
            loss.backward()
            nn.utils.clip_grad_norm_(net.parameters(), 1.0)
            opt.step()
        m = metrics(net, valid, check)
        score = objective(m, args.weights)
        if matched:
            bp, bq = paired_loss(net, matched[1])
            score += args.fork_weight * (
                args.weights[1] * bp.item() + args.weights[2] * bq.item()
            )
            m["paired"] = paired_metrics(net, matched[1])
        history.append(dict(epoch=epoch + 1, score=score, **m))
        if score < best:
            chosen = copy.deepcopy(net)
            best = score
        print(
            epoch + 1,
            round(score, 5),
            round(m["log_loss"], 5),
            round(m["policy_regret"], 5),
            flush=True,
        )
    return chosen, history


@torch.no_grad()
def artifact(base, net, items, args):
    model = copy.deepcopy(base)
    planner = model["planner"]
    ordered = sorted((a for a in items if len(a[1]) <= 4), key=lambda a: len(a[0][1]))
    sample = [ordered[0], ordered[len(ordered) // 2], ordered[-1]]
    obs, a, *_ = menus(sample)
    v, p, q, aux = net.heads(net.representation(*obs), a)
    weights = export(net)
    planner.update(
        schema="ironsmith-planner-v3",
        value=weights[:11],
        joint=weights[11:],
        simulations=args.simulations,
        blend=args.blend,
        checks=[[r[0], float(v[i])] for i, r in enumerate(sample)],
        joint_checks=[
            [
                r[0],
                r[1],
                p[i, : len(r[1])].tolist(),
                q[i, : len(r[1])].tolist(),
                aux[i].tolist(),
            ]
            for i, r in enumerate(sample)
        ],
    )
    planner.pop("allocation", None)
    if args.selective:
        planner["allocation"] = "spells-v1"
    if args.compare:
        planner["allocation"] = "compare-v1"
    if getattr(args, "filter_cards", False):
        planner["allocation"] = "filter-v1"
    if getattr(args, "aim", False):
        planner["allocation"] = "aim-v1"
    if getattr(args, "variable", False):
        planner["allocation"] = "variable-v2"
    return model


def train(args):
    torch.set_num_threads(2)
    torch.manual_seed(args.seed)
    base = json.loads(args.model.read_text())
    decks = json.loads(args.decks.read_text())["decks"]
    examples, items = groups(args.replay, args.root, decks, args.validation, args.held)
    print("splits", list(map(len, examples)), list(map(len, items)), flush=True)
    net = Joint(base["planner"]["value"], args.relative)
    reference = assess(net, examples[2])
    del reference["per_game"]
    matched = (
        counterfactuals(args.forks, args.root, args.validation, args.held)
        if args.forks
        else None
    )
    chosen, history = fit(net, examples, items, args, matched)
    out = artifact(base, chosen, items[0], args)
    result = dict(
        parameters=sum(t.numel() for t in net.parameters()),
        reference=reference,
        history=history,
        validation=metrics(chosen, examples[1], items[1]),
        test=metrics(chosen, examples[2], items[2]),
        config=vars(args),
        snapshots=list(map(len, examples)),
        decisions=list(map(len, items)),
    )
    if matched:
        result["paired"] = [paired_metrics(chosen, items) for items in matched]
    args.output.mkdir()
    (args.output / "policy.json").write_text(
        json.dumps(out, sort_keys=True, allow_nan=False)
    )
    (args.output / "metrics.json").write_text(
        json.dumps(result, default=str, indent=2, allow_nan=False)
    )
    print(result["test"])


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    for k in ["root", "decks", "model", "output"]:
        p.add_argument(k, type=Path)
    p.add_argument("--replay", type=Path)
    p.add_argument("--relative", action="store_true")
    mode = p.add_mutually_exclusive_group()
    mode.add_argument("--selective", action="store_true")
    mode.add_argument("--compare", action="store_true")
    mode.add_argument("--filter-cards", action="store_true")
    mode.add_argument("--aim", action="store_true")
    mode.add_argument("--variable", action="store_true")
    p.add_argument("--forks", type=Path)
    p.add_argument("--human", type=Path)
    p.add_argument("--human-weight", type=float, default=0.45)
    p.add_argument("--fork-weight", type=float, default=0.25)
    p.add_argument("--seed", type=int, default=980311)
    p.add_argument("--validation", nargs="+", type=int, required=True)
    p.add_argument("--held", nargs="+", type=int, required=True)
    p.add_argument("--weights", nargs=4, type=float, default=[1.0, 0.55, 0.6, 0.2])
    p.add_argument("--lr", type=float, default=0.0003)
    p.add_argument("--head-lr", type=float, default=0.003)
    p.add_argument("--epochs", type=int, default=16)
    p.add_argument("--blend", type=float, default=0.35)
    p.add_argument("--simulations", type=int, default=4)
    args = p.parse_args()
    if not (
        0 <= args.blend <= 1
        and args.epochs > 0
        and min(args.weights) > 0
        and args.lr > 0
        and args.head_lr > 0
        and args.fork_weight >= 0
        and args.human_weight >= 0
        and 0 < args.simulations <= 1024
    ):
        p.error("invalid loss weights, blend, epochs or search budget")
    train(args)
