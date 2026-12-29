"""Train a card-level transformer on native IronSmith self-play. See TRANSFORMER.md."""
import argparse
from collections import defaultdict
import json
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import time

import torch
from torch import nn
from torch.nn import functional as F

from duels import schedule

LAB = Path(__file__).resolve().parent
TOKENS, WIDTH, HEADS, LAYERS = 64, 256, 8, 6
POLICY, HISTORY, SUMMARY = 6, 7, 8
SCHEMA = "iron-transformer-v1"


def collect(args):
    root = args.root
    root.mkdir(parents=True, exist_ok=True)
    pool = args.source / "creatures.json"
    size = len(json.loads(pool.read_text())["decks"])
    games = list(schedule(size, args.first, args.rounds))
    env = {k: v for k, v in os.environ.items() if not k.startswith("IRONSMITH_")}
    env["IRONSMITH_TRANSFORMER_RECORD"] = "1"
    cmd = [args.binary, "belief-play", pool, args.source / "pilot.json",
           LAB / "diverse-deep.bin", str(args.workers)]
    dest = root / "positions.jsonl"
    if dest.exists():
        raise FileExistsError(dest)
    start = time.perf_counter()
    with TemporaryDirectory(dir=root) as tmp:
        path = Path(tmp) / dest.name
        with path.open("wb") as out:
            subprocess.run(cmd, input=json.dumps(games).encode(), env=env, stdout=out, check=True)
        positions = completed = menus = 0
        with path.open("rb") as stream:
            for (seed, pair), row in zip(games, map(json.loads, stream), strict=True):
                if (seed, pair) != (row["seed"], row["pair"]):
                    raise ValueError("schedule mismatch")
                if not row["error"] and row["winner"] is not None:
                    completed += 1
                    positions += len(row.get("positions", []))
                    menus += sum(x[0]+x[1] for x in row["coverage"])
        if not positions:
            raise ValueError("no positions, rebuild ai_duel with transformer recording")
        os.link(path, dest)
    print(dict(games=completed, scheduled=len(games), menus=menus, positions=positions,
               seconds=time.perf_counter()-start))


def encode(row, history, cards, phases):
    """Return only the current observation. The caller appends targets separately."""
    tokens, features = [[SUMMARY, 0, 0, 0]], [[0.] * 48]
    for zone, name, attrs in row["cards"]:
        tokens.append([zone, cards.get(name, 1), 0, 0])
        features.append([0.] * 26 + attrs)
    start = len(tokens)
    for (obj, other), attrs in row["actions"]:
        if not 0 <= obj < start or not 0 <= other < start:
            raise ValueError("action references a non-visible card")
        tokens.append([POLICY, tokens[obj][1], obj, other])
        features.append(attrs)
    if len(tokens) > TOKENS:
        return None  # Never discard part of a legal menu.
    for name, attrs in reversed(history[-4:]):
        if len(tokens) == TOKENS:
            break
        tokens.append([HISTORY, name, 0, 0])
        features.append(attrs)
    phase = phases.get(row["phase"], 0)
    return tokens, features, row["state"] + [min(row["turn"], 40) / 40], phase, start


def records(root):
    with (root / "positions.jsonl").open("rb") as stream:
        for game in map(json.loads, stream):
            if not game["error"] and game["winner"] is not None:
                yield game


def pack(args):
    import numpy as np
    root = args.root
    names, phases, seeds = set(), set(), set()
    count = 0
    for game in records(root):
        if game["seed"] in seeds:
            raise ValueError("duplicate game")
        seeds.add(game["seed"])
        for row in game["positions"]:
            count += 1
            if not held_out(game["seed"]):
                names.update(c[1] for c in row["cards"])
                phases.add(row["phase"])
    if len(names) > 510 or len(phases) > 31:
        raise ValueError("vocabulary exceeds model dimensions")
    cards = {v: i+2 for i, v in enumerate(sorted(names))}
    phases = {v: i+1 for i, v in enumerate(sorted(phases))}
    ids = np.zeros((count, TOKENS, 4), dtype=np.int64)
    feat = np.zeros((count, TOKENS, 48), dtype=np.float32)
    state = np.zeros((count, 225), dtype=np.float32)
    phase = np.zeros(count, dtype=np.int64)
    choice = np.zeros(count, dtype=np.int64)
    targets = np.zeros((count, 6), dtype=np.float32)
    seed = np.zeros(count, dtype=np.int64)
    n = 0
    for game in records(root):
        history = defaultdict(list)
        for row in game["positions"]:
            seat = row["seat"]
            data = encode(row, history[seat], cards, phases)
            if data is None:
                continue
            idx, x, state[n], phase[n], start = data
            if not 0 <= row["pick"] < len(row["actions"]):
                raise ValueError("invalid teacher selection")
            ids[n, :len(idx)], feat[n, :len(idx)] = idx, x
            choice[n] = start + row["pick"]
            targets[n] = [seat == game["winner"], *row["hand_labels"]]
            seed[n] = game["seed"]
            history[seat].append((idx[choice[n]][1], x[choice[n]]))
            n += 1
    tensors = [torch.from_numpy(a[:n].copy()) for a in (ids, feat, state, phase, choice, targets, seed)]
    torch.save(dict(schema=SCHEMA, cards=cards, phases=phases, tensors=tensors), root / "tokens.pt")
    print(dict(games=len(seeds), positions=n, oversize=count-n, cards=len(cards),
               mean_tokens=round(float((tensors[0][:,:,0]!=0).sum()/n), 1)))


def held_out(seed):
    # One fifth of whole deals, including all decisions from both players.
    return seed % 5 == 0


class Block(nn.Module):
    def __init__(self):
        super().__init__()
        self.norm = nn.LayerNorm(WIDTH)
        self.qkv = nn.Linear(WIDTH, 3*WIDTH)
        self.out = nn.Linear(WIDTH, WIDTH)
        self.ff = nn.Sequential(nn.LayerNorm(WIDTH), nn.Linear(WIDTH, 1024),
                                nn.GELU(), nn.Linear(1024, WIDTH))

    def forward(self, x, valid):
        b, t, _ = x.shape
        q, k, v = self.qkv(self.norm(x)).view(b, t, 3, HEADS, WIDTH//HEADS).permute(2, 0, 3, 1, 4)
        attended = F.scaled_dot_product_attention(q, k, v, attn_mask=valid)
        x = x + self.out(attended.transpose(1, 2).reshape(b, t, WIDTH))
        return x + self.ff(x)


class DuelTransformer(nn.Module):
    def __init__(self):
        super().__init__()
        self.kind = nn.Embedding(9, WIDTH, padding_idx=0)
        self.card = nn.Embedding(512, WIDTH, padding_idx=0)
        self.phase = nn.Embedding(32, WIDTH)
        self.pos = nn.Embedding(TOKENS, WIDTH)
        self.other = nn.Embedding(TOKENS, WIDTH, padding_idx=0)
        self.attrs = nn.Linear(48, WIDTH)
        self.summary = nn.Linear(225, WIDTH)
        self.blocks = nn.ModuleList(Block() for _ in range(LAYERS))
        self.norm = nn.LayerNorm(WIDTH)
        self.policy = nn.Linear(WIDTH, 1)
        self.outcome = nn.Linear(WIDTH, 6)

    def forward(self, ids, features, state, phase):
        kind, card, obj, other = ids.unbind(-1)
        valid = (kind != 0)[:, None, None, :]
        x = self.attrs(features) + self.kind(kind) + self.card(card)
        x = x + self.pos.weight[:x.shape[1]] + self.other(other)
        x = x + self.pos(obj) * (obj != 0).unsqueeze(-1)
        summary = self.summary(state) + self.phase(phase)
        x = torch.cat((x[:, :1] + summary[:, None], x[:, 1:]), dim=1)
        for block in self.blocks:
            x = block(x, valid)
        x = self.norm(x)
        policy = self.policy(x).squeeze(-1).masked_fill(kind != POLICY, -1e4)
        return policy, self.outcome(x[:, 0])


def load(root):
    packed = torch.load(root / "tokens.pt", map_location="cpu", weights_only=True)
    if packed["schema"] != SCHEMA:
        raise ValueError("unsupported dataset")
    *data, seeds = packed.pop("tensors")
    valid = held_out(seeds)
    if not valid.any() or valid.all():
        raise ValueError("need both training and validation games")
    lengths = (data[0][:, :, 0] != 0).sum(-1)
    return packed, data, lengths, valid


def batches(lengths, selected, batch_size, bucket, rng):
    groups = (16, 32, 48, 64) if bucket else (64,)
    plans = []
    lower = 0
    for limit in groups:
        idx = (selected & (lengths > lower) & (lengths <= limit)).nonzero().flatten()
        lower = limit
        if len(idx):
            if rng is not None:
                idx = idx[torch.randperm(len(idx), generator=rng)]
            plans.extend((part, limit) for part in idx.split(batch_size))
    if rng is not None:
        plans = [plans[i] for i in torch.randperm(len(plans), generator=rng)]
    return plans


def fetch(data, plan):
    idx, limit = plan
    idx = idx.to(data[0].device)
    return [a[:, :limit].index_select(0, idx) if i < 2 else a.index_select(0, idx)
            for i, a in enumerate(data)]


def step(model, opt, batch, amp):
    ids, features, state, phases, choice, targets = batch
    opt.zero_grad(set_to_none=True)
    with torch.autocast(device_type=ids.device.type, dtype=torch.float16, enabled=amp):
        policy, scores = model(ids, features, state, phases)
    p = F.cross_entropy(policy.float(), choice)
    v = F.binary_cross_entropy_with_logits(scores[:, 0].float(), targets[:, 0])
    h = F.binary_cross_entropy_with_logits(scores[:, 1:].float(), targets[:, 1:])
    loss = p + v + .25*h
    loss.backward()
    nn.utils.clip_grad_norm_(model.parameters(), 1.)
    opt.step()
    return loss.detach()


def sync(device):
    if device == "mps":
        torch.mps.synchronize()


def initialize(device):
    torch.manual_seed(42)
    net = DuelTransformer().to(device)
    return net, torch.optim.AdamW(net.parameters(), lr=0.0002)


def bench(args, data, lengths, valid):
    results = []
    for size in args.batches:
        for bucket in ([False, True] if args.compare else [args.bucket]):
            net, opt = initialize(args.device)
            plans = batches(lengths, ~valid, size, bucket, torch.Generator().manual_seed(43))
            plans = [p for p in plans if p[0].numel() == size]
            if not plans:
                raise ValueError("batch larger than dataset")
            # Warm the optimizer and each input shape, then measure device-resident
            # sampling, forward, loss, backward, clipping and AdamW together.
            for limit in sorted(set(p[1] for p in plans)):
                step(net, opt, fetch(data, next(p for p in plans if p[1] == limit)), args.amp)
            for i in range(2):
                step(net, opt, fetch(data, plans[i % len(plans)]), args.amp)
            sync(args.device)
            start = time.perf_counter()
            losses, tokens = [], 0
            for i in range(args.steps):
                plan = plans[i % len(plans)]
                losses.append(step(net, opt, fetch(data, plan), args.amp))
                tokens += size * plan[1]
            sync(args.device)
            seconds = time.perf_counter() - start
            if not torch.isfinite(torch.stack(losses)).all():
                raise ValueError("nonfinite loss")
            n = size * args.steps
            result = dict(device=args.device, amp=args.amp, batch=size, bucket=bucket,
                          positions=n, padded_tokens=tokens, seconds=seconds,
                          positions_s=n/seconds, loss=losses[-1].item())
            print(json.dumps(result), flush=True)
            results.append(result)
            del opt, net
    (args.root / f"bench-{args.device}-{'amp' if args.amp else 'fp32'}.json").write_text(
        json.dumps(results, indent=2))


@torch.no_grad()
def validate(net, data, plans):
    net.eval()
    running = []
    for plan in plans:
        ids, x, s, phase, choice, y = fetch(data, plan)
        logits, scores = net(ids, x, s, phase)
        running.append(torch.stack([
            F.cross_entropy(logits, choice, reduction="sum"),
            (logits.argmax(-1) == choice).float().sum(),
            F.binary_cross_entropy_with_logits(scores[:, 0], y[:, 0], reduction="sum"),
            ((scores[:, 0] >= 0) == (y[:, 0] > .5)).float().sum(),
            F.binary_cross_entropy_with_logits(scores[:, 1:], y[:, 1:], reduction="sum") / 5,
        ]))
    means = torch.stack(running).sum(0) / sum(len(p[0]) for p in plans)
    if not torch.isfinite(means).all():
        raise ValueError("nonfinite validation scores")
    return dict(zip(["policy_ce", "policy_accuracy", "value_bce", "value_accuracy",
                     "belief_bce"], means.tolist()))


def train(args, meta, data, lengths, valid):
    net, opt = initialize(args.device)
    rng = torch.Generator().manual_seed(43)
    validation = batches(lengths, valid, args.batch, args.bucket, None)
    metrics = []
    best = float("inf")
    name = args.root / args.name
    if name.with_suffix(".pt").exists():
        raise FileExistsError("choose a fresh --name for this run")
    start = time.perf_counter()
    for epoch in range(args.epochs + 1):
        n, seconds, losses = 0, 0., []
        if epoch:
            net.train()
            plans = batches(lengths, ~valid, args.batch, args.bucket, rng)
            sync(args.device)
            begin = time.perf_counter()
            for plan in plans:
                loss = step(net, opt, fetch(data, plan), args.amp)
                n += len(plan[0])
                losses.append(loss * len(plan[0]))
            sync(args.device)
            seconds = time.perf_counter() - begin
            if not torch.isfinite(torch.stack(losses)).all():
                raise ValueError("nonfinite training loss")
        row = validate(net, data, validation)
        row.update(epoch=epoch, seconds=seconds, positions=n, positions_s=n/seconds if n else 0,
                   train_loss=(torch.stack(losses).sum()/n).item() if n else None)
        print(json.dumps(row), flush=True)
        metrics.append(row)
        score = row["policy_ce"] + row["value_bce"] + .25*row["belief_bce"]
        if epoch and score < best:
            best = score
            torch.save(dict(**meta, epoch=epoch, parameters=sum(p.numel() for p in net.parameters()),
                            model={k: v.cpu() for k, v in net.state_dict().items()}),
                       name.with_suffix(".pt"))
        name.with_suffix(".json").write_text(json.dumps(dict(
            device=args.device, torch=str(torch.__version__), batch=args.batch, amp=args.amp,
            bucket=args.bucket, validation=int(valid.sum()), epochs=metrics,
            elapsed=time.perf_counter()-start), indent=2))


def evaluate(args, meta, data, lengths, valid):
    checkpoint = torch.load(args.root / f"{args.name}.pt", weights_only=True, map_location="cpu")
    if any(checkpoint[key] != meta[key] for key in ("schema", "cards", "phases")):
        raise ValueError("checkpoint vocabulary does not match the packed data")
    model = DuelTransformer()
    model.load_state_dict(checkpoint["model"])
    plans = batches(lengths, valid, args.batch, args.bucket, None)
    print(json.dumps(dict(epoch=checkpoint["epoch"],
                          **validate(model.to(args.device), data, plans))))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("mode", choices=["collect", "pack", "bench", "train", "evaluate"])
    parser.add_argument("--source", type=Path, default=Path("target/belief"))
    parser.add_argument("--binary", default="target/release/examples/ai_duel")
    parser.add_argument("--workers", type=int, default=8)
    parser.add_argument("--rounds", type=int, default=4)
    parser.add_argument("--first", type=int, default=716000000)
    parser.add_argument("--device", choices=["cpu", "mps"], default="cpu")
    parser.add_argument("--threads", type=int, default=4)
    parser.add_argument("--amp", action="store_true", help="MPS float16 autocast")
    parser.add_argument("--bucket", action=argparse.BooleanOptionalAction, default=True)
    parser.add_argument("--compare", action="store_true", help="benchmark both padding modes")
    parser.add_argument("--batches", nargs="+", type=int, default=[32, 64, 128])
    parser.add_argument("--steps", type=int, default=16)
    parser.add_argument("--batch", type=int, default=64)
    parser.add_argument("--epochs", type=int, default=3)
    parser.add_argument("--name", default="duel")
    args = parser.parse_args()
    if min(args.steps, args.batch, args.epochs, args.rounds, args.threads, *args.batches) < 1:
        parser.error("counts must be positive")
    if args.device == "mps" and not torch.backends.mps.is_available():
        parser.error("Metal unavailable in this process")
    if args.amp and args.device != "mps":
        parser.error("--amp requires --device mps")
    torch.set_num_threads(args.threads)
    if args.mode == "collect":
        return collect(args)
    if args.mode == "pack":
        return pack(args)
    meta, data, lengths, valid = load(args.root)
    print(dict(parameters=sum(p.numel() for p in DuelTransformer().parameters()),
               training=int((~valid).sum()), validation=int(valid.sum())), flush=True)
    data = [x.to(args.device) for x in data]
    if args.mode == "bench":
        bench(args, data, lengths, valid)
    elif args.mode == "evaluate":
        evaluate(args, meta, data, lengths, valid)
    else:
        train(args, meta, data, lengths, valid)


if __name__ == "__main__":
    main()
