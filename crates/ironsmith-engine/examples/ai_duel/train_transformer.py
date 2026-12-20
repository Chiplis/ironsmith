"""Train a search leaf value challenger on native positions, holding out entire lists."""

import argparse
import copy
import json
from pathlib import Path
import random
import torch
from torch import nn
from torch.nn import functional as F
from train_roadmap import Value, pack


class Block(nn.Module):
    def __init__(self):
        super().__init__()
        self.qkv = nn.Linear(32, 96)
        self.proj = nn.Linear(32, 32)
        self.up = nn.Linear(32, 64)
        self.down = nn.Linear(64, 32)

    def forward(self, h, mask):
        b, n, _ = h.shape
        q, k, v = (
            self.qkv(F.layer_norm(h, (32,)))
            .view(b, n, 3, 4, 8)
            .permute(2, 0, 3, 1, 4)
            .unbind()
        )
        logits = (q @ k.transpose(-1, -2)) * (8**-0.5)
        weights = logits.masked_fill(~mask[:, None, None, :], -torch.inf).softmax(-1)
        context = (weights @ v).transpose(1, 2).reshape(b, n, 32)
        h = h + self.proj(context)
        return h + self.down(self.up(F.layer_norm(h, (32,))).relu())


class Transformer(nn.Module):
    def __init__(self):
        super().__init__()
        self.embed = nn.Linear(64, 32)
        self.blocks = nn.ModuleList([Block(), Block()])
        self.head = nn.Linear(80, 32)
        self.out = nn.Linear(32, 1)

    def representation(self, global_, tokens, mask):
        h = self.embed(tokens)
        for block in self.blocks:
            h = block(h, mask)
        pooled = (F.layer_norm(h, (32,)) * mask.unsqueeze(-1)).sum(1) / mask.sum(
            1, True
        )
        return self.head(torch.cat((global_, pooled), 1)).relu()

    def forward(self, global_, tokens, mask):
        return self.out(self.representation(global_, tokens, mask)).flatten()


def linear(net):
    return [l for l in net.modules() if isinstance(l, nn.Linear)]


def export(net):
    return [[l.weight.detach().tolist(), l.bias.detach().tolist()] for l in linear(net)]


def restore(net, weights):
    with torch.no_grad():
        for l, (w, b) in zip(linear(net), weights, strict=True):
            l.weight.copy_(torch.tensor(w))
            l.bias.copy_(torch.tensor(b))
    return net


def data(root, decks, validation, held):
    if set(validation) & set(held):
        raise ValueError("overlapping splits")
    parts = [[], [], []]
    owners = {}
    seen = set()
    for path in sorted(root.glob("*.jsonl"), key=lambda p: int(p.stem)):
        idx = int(path.stem)
        split = 2 if idx in held else 1 if idx in validation else 0
        for line in path.read_text().splitlines():
            g = json.loads(line)
            key = (tuple(g["pair"]), g["seed"])
            if (
                key in seen
                or g["error"]
                or not g["positions"]
                or g["seat"] != 2
                or g["winner"] not in (0, 1, None)
            ):
                raise ValueError(f"bad game {key}")
            seen.add(key)
            for i in g["pair"]:
                d = decks[i]
                main = tuple(sorted(d["main"].items()))
                if d["split"] != "train" or owners.setdefault(main, split) != split:
                    raise ValueError("deck overlap or reserved test list")
            n = len(g["positions"])
            for turn, actor, (x, t) in g["positions"]:
                if (
                    len(x) != 48
                    or not 2 <= len(t) <= 96
                    or not all(len(c) == 64 for c in t)
                    or not all(c[15] == 1 for c in t[-2:])
                    or any(c[1] and c[6] != 1 for c in t)
                ):
                    raise ValueError("invalid observation")
                target = 0.5 if g["winner"] is None else float(g["winner"] == actor)
                parts[split].append(((x, t), target, 1 / n, idx, g["seed"]))
    if not all(parts):
        raise ValueError("missing split")
    return parts


def batches(samples, seed=None):
    order = sorted(samples, key=lambda e: len(e[0][1]))
    rng = random.Random(seed)
    if seed is not None:
        chunks = [order[i : i + 192] for i in range(0, len(order), 192)]
        for c in chunks:
            rng.shuffle(c)
        order = sum(chunks, [])
    batches = [order[i : i + 48] for i in range(0, len(order), 48)]
    if seed is not None:
        rng.shuffle(batches)
    for batch in batches:
        p, y, w, ids, seeds = zip(*batch)
        yield pack(p), torch.tensor(y), torch.tensor(w), ids, seeds


@torch.no_grad()
def assess(net, examples):
    scores = {}
    net.eval()
    for x, y, w, ids, seeds in batches(examples):
        pred = net(*x)
        losses = F.binary_cross_entropy_with_logits(pred, y, reduction="none")
        for idx, seed, contrib in zip(
            ids,
            seeds,
            (
                torch.stack(
                    (
                        losses,
                        (pred.sigmoid() - y).square(),
                        ((pred > 0) == (y > 0.5)).float(),
                    ),
                    1,
                )
                * w[:, None]
            ).tolist(),
        ):
            row = scores.setdefault(f"{idx}/{seed}", [0.0, 0.0, 0.0])
            for i, v in enumerate(contrib):
                row[i] += v
    return dict(
        games=len(scores),
        positions=len(examples),
        **dict(
            zip(
                ("log_loss", "brier", "accuracy"),
                [sum(c) / len(scores) for c in zip(*scores.values())],
            )
        ),
        per_game=scores,
    )


WARM = None


def fit(kind, train, valid, seed, epochs, lr, dropout):
    torch.manual_seed(seed)
    net = kind()
    if kind is Transformer and WARM is not None:
        restore(net, WARM)
    opt = torch.optim.AdamW(net.parameters(), lr=lr, weight_decay=0.02)
    best = float("inf")
    history = []
    # Every game contributes one unit of loss, including very short games.
    scale = len(train) / sum(x[2] for x in train)
    for epoch in range(epochs):
        net.train()
        for x, y, w, _, _ in batches(train, seed + epoch):
            # Mask individual compiled features during training only. Zone,
            # owner, state and both starting-list summaries remain intact.
            if dropout:
                g, t, mask = x
                features = t[:, :, 16:]
                noisy = torch.where(
                    t[:, :, 15:16].bool(), features, F.dropout(features, p=dropout)
                )
                x = (g, torch.cat((t[:, :, :16], noisy), 2), mask)
            opt.zero_grad()
            loss = F.binary_cross_entropy_with_logits(net(*x), y, weight=w * scale)
            loss.backward()
            nn.utils.clip_grad_norm_(net.parameters(), 1.0)
            opt.step()
        score = assess(net, valid)["log_loss"]
        history.append(score)
        if score < best:
            best = score
            chosen = copy.deepcopy(net)
        print(kind.__name__, epoch + 1, round(score, 5), flush=True)
    return chosen, history


def train(args):
    torch.set_num_threads(2)
    base = json.loads(args.baseline.read_text())
    train, valid, test = data(
        args.root,
        json.loads(args.decks.read_text())["decks"],
        args.validation,
        args.held,
    )
    try:
        nets = {"original": restore(Value(), base["planner"]["value"])}
    except (RuntimeError, ValueError):
        nets = {"original": restore(Transformer(), base["planner"]["value"])}
    history = {}
    global WARM
    if args.warm:
        WARM = base["planner"]["value"]
    for key, kind in ([("deep", Transformer)] if args.warm else [("single", Value), ("deep", Transformer)]):
        nets[key], history[key] = fit(
            kind, train, valid, args.seed, args.epochs, args.lr, args.dropout
        )
    args.output.mkdir()
    result = dict(
        seed=args.seed, lr=args.lr, dropout=args.dropout, history=history, models={}
    )
    sample = [p for p, _, _, _, _ in sorted(train, key=lambda a: len(a[0][1]))]
    sample = [sample[0], sample[len(sample) // 2], sample[-1]]
    for name, net in nets.items():
        metrics = dict(
            parameters=sum(t.numel() for t in net.parameters()),
            valid=assess(net, valid),
            test=assess(net, test),
        )
        result["models"][name] = metrics
        print(
            name,
            {k: v for k, v in metrics["test"].items() if k != "per_game"},
            flush=True,
        )
        policy = copy.deepcopy(base)
        planner = policy["planner"]
        planner["simulations"] = 4
        planner["schema"] = (
            "ironsmith-planner-v2" if name == "deep" else "ironsmith-planner-v1"
        )
        planner["value"] = export(net)
        planner["checks"] = list(zip(sample, net(*pack(sample)).detach().tolist()))
        (args.output / (name + ".json")).write_text(json.dumps(policy, sort_keys=True))
    (args.output / "results.json").write_text(json.dumps(result, indent=2))


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    for k in ["root", "decks", "baseline", "output"]:
        p.add_argument(k, type=Path)
    p.add_argument("--validation", type=int, nargs="+", required=True)
    p.add_argument("--held", type=int, nargs="+", required=True)
    p.add_argument("--seed", type=int, default=950113)
    p.add_argument("--epochs", type=int, default=8)
    p.add_argument("--lr", type=float, default=0.002)
    p.add_argument("--dropout", type=float, default=0.0)
    p.add_argument("--warm", action="store_true")
    args = p.parse_args()
    if not 0 <= args.dropout < 1 or not 0 < args.lr <= 1 or args.epochs < 1:
        p.error("invalid training parameters")
    train(args)
