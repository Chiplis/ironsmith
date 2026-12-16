"""Paired A/B experiment on complete collect125 teacher games. See JEPA.md."""

import argparse
import copy
import gzip
import hashlib
import json
import math
import random
import time
from collections import Counter, defaultdict
from pathlib import Path

import numpy as np
import torch
from torch import nn
from torch.nn import functional as F

from export import export
from network import PIN, dataset, model, restore, vocabulary_hash
from scale125 import DEVICE, batch, copy_to_device, objective, records, validate
from volume import draws


def transitions(game):
    """Attach the next encoded observation of this seat before shuffling.

    records() traverses a single game backwards. The collector returns base
    to the engine, whereas sparse search samples don't store the move played.
    """
    following = {}
    for record in records(game):
        raw, row, _ = record
        if "visits" in row or "q" in row:
            raise ValueError("expected full teacher trajectories, not search roots")
        seat, pick = row["actor"], row["base"]
        if seat not in (0, 1) or not 0 <= pick < raw[4] or raw[4] < 2:
            raise ValueError("bad actor or option")
        yield record, following.get(seat)
        following[seat] = raw


def batches(pairs, seed, size=128):
    # Match scale125.minibatches, keeping targets aligned across token buckets.
    groups = defaultdict(list)
    rng = random.Random(seed)
    pairs = list(pairs)
    rng.shuffle(pairs)
    for pair in pairs:
        length = pair[0][0][2]
        groups[max(64, 32 * ((length + 31) // 32))].append(pair)
    todo = [
        (group[i : i + size], t)
        for t, group in groups.items()
        for i in range(0, len(group), size)
    ]
    rng.shuffle(todo)
    for items, t in todo:
        yield batch([r for r, _ in items], t), items


def targets(items, device):
    # Only compact observations enter the target. No next move, truth or result.
    encoded, ids, picks, alternatives = [], [], [], []
    for i, ((raw, row, _), future) in enumerate(items):
        if future is None:
            continue
        encoded.append(future)
        ids.append(i)
        picks.append(raw[3] + row["base"])
        alternatives.append(raw[3] + (row["base"] + 1) % raw[4])
    if not ids:
        return None
    data = dataset.decode(
        np.frombuffer(b"".join(encoded), np.uint8),
        np.cumsum([0] + list(map(len, encoded))),
        np.arange(len(ids)),
    )
    x = tuple(torch.from_numpy(data[k]).to(device) for k in model.INPUTS[:-1])
    return x, *(torch.tensor(a, device=device) for a in (ids, picks, alternatives))


def features(net, inputs):
    # Tap the shared encoder outputs in the original objective's forward pass.
    # Keep the pinned upstream Net and baseline training code untouched.
    cache = {}

    def capture(name):
        def save(module, args):
            cache[name] = args[0]

        return save

    with net.policy.register_forward_pre_hook(
        capture("tokens")
    ), net.value.register_forward_pre_hook(capture("summary")):
        loss, _ = objective(net, inputs)
    return loss, cache["tokens"], cache["summary"]


class JEPA(nn.Module):
    def __init__(self, net, decay):
        super().__init__()
        w = net.config.width
        self.decay = decay
        self.target = copy.deepcopy(net).eval().requires_grad_(False)
        self.predict = nn.Sequential(
            nn.Linear(3 * w, 4 * w), nn.GELU(), nn.Linear(4 * w, 2 * w)
        )

    @torch.no_grad()
    def update(self, net):
        # Cantrip buffers (including frozen text) are constant.
        for t, p in zip(self.target.parameters(), net.parameters(), strict=True):
            t.lerp_(p, 1 - self.decay)

    def forward(self, tokens, summary, future, compare=False):
        x, ids, picks, other = future
        with torch.no_grad():
            _, goal = self.target.body(*x)

        def distances(actions):
            h = torch.cat((summary[ids], tokens[ids, actions]), dim=-1)
            return 1 - F.cosine_similarity(self.predict(h), goal)

        actual = distances(picks)
        if compare:
            return actual, distances(other), goal
        return actual.mean()


@torch.no_grad()
def diagnostics(net, jepa, valid):
    net.eval()
    values = []
    for b, items in batches(valid, 800):
        future = targets(items, DEVICE)
        if future is None:
            continue
        _, tokens, summary = features(net, copy_to_device(b))
        values.append(jepa(tokens, summary, future, compare=True))
    actual, other, goals = (torch.cat(col).cpu() for col in zip(*values))
    return dict(
        pairs=len(actual),
        distance=actual.mean().item(),
        alternate_distance=other.mean().item(),
        actual_closer=(actual < other).float().mean().item(),
        target_std=goals.std(dim=0, unbiased=False).mean().item(),
    )


def chunk(start, count, panel, stats, hashes, valid):
    train = []
    for i in range(start, start + count):
        path = Path("teacher") / f"{i:04}.json.gz"
        data = path.read_bytes()
        hashes[str(path)] = hashlib.sha256(data).hexdigest()
        games = json.loads(gzip.decompress(data))
        if len(games) != 6:
            raise ValueError(f"incomplete shard {i}")
        for j, g in enumerate(games):
            if (
                g["seed"] != 125000000 + i * 100 + j
                or tuple(g["pair"]) != panel[i % len(panel)]
            ):
                raise ValueError(f"unexpected deal in {path}")
            if g["error"]:
                stats["errors"] += 1
                continue
            held = i < 48 and j == 5
            dest = valid if held else train
            split = "valid" if held else "train"
            stats[split + "_games"] += 1
            stats[split + "_skipped"] += g["skipped"]
            for pair in transitions(g):
                stats[split + "_rows"] += 1
                stats[split + "_pairs"] += int(pair[1] is not None)
                dest.append(pair)
    return train


def save(net, path, stages, example):
    net.cpu().eval()
    train_path = path.with_suffix(".train.pt")
    torch.save(
        dict(
            net=net.state_dict(),
            config=model.config_dict(net.config),
            pin=PIN,
            vocab=vocabulary_hash(),
            epoch=stages,
        ),
        train_path,
    )
    export(train_path, path)
    served = restore(path)
    with torch.no_grad():
        for a, b in zip(net(*example), served(*example), strict=True):
            torch.testing.assert_close(a, b, rtol=0, atol=0)


def run(out, shards, width, weight, decay, seed):
    if shards < 12 or shards % 12 or not (0 < weight < math.inf and 0 <= decay < 1):
        raise ValueError(
            "use complete 12-shard stages, positive weight and EMA in [0,1)"
        )
    panel = draws()
    table = restore("v124.pt").table.numpy()
    a = model.build(
        model.Config(width=width, ffn=4 * width, q_head=True), table, seed=seed
    )
    b = copy.deepcopy(a)
    torch.manual_seed(seed)
    jepa = JEPA(b, decay).to(DEVICE)
    nets = {"A": a.to(DEVICE), "B": b.to(DEVICE)}
    lr = 0.001 * (32 / width) ** 0.5
    opts = [torch.optim.AdamW(net.parameters(), lr=lr) for net in nets.values()]
    opts[1].add_param_group({"params": jepa.predict.parameters()})
    out.mkdir(parents=True, exist_ok=False)
    stats, hashes, valid, stages = Counter(), {}, [], []
    for offset in range(0, shards, 12):
        start = time.monotonic()
        pairs = chunk(offset, 12, panel, stats, hashes, valid)
        sums = torch.zeros(3, device=DEVICE)
        n = 0
        for opt in opts:
            for group in opt.param_groups:
                group["lr"] = lr if offset < 0.75 * shards else lr * 0.65
        for cpu, items in batches(pairs, seed + len(stages)):
            inputs = copy_to_device(cpu)
            future = targets(items, DEVICE)
            for opt in opts:
                opt.zero_grad(set_to_none=True)
            base, _ = objective(a, inputs)
            base.backward()
            main, tokens, summary = features(b, inputs)
            aux = jepa(tokens, summary, future) if future else main.new_zeros(())
            (main + weight * aux).backward()
            for opt in opts:
                params = [p for group in opt.param_groups for p in group["params"]]
                nn.utils.clip_grad_norm_(params, 1.0)
                opt.step()
            jepa.update(b)
            k = len(future[1]) if future else 0
            n += k
            sums += torch.stack(
                [
                    base.detach() * len(items),
                    main.detach() * len(items),
                    aux.detach() * k,
                ]
            )
        sa, sb, sj = sums.tolist()
        if not n or not all(map(math.isfinite, (sa, sb, sj))):
            raise ValueError("no pairs or non-finite loss")
        stages.append(
            dict(
                rows=len(pairs),
                pairs=n,
                A=sa / len(pairs),
                B=sb / len(pairs),
                distance=sj / n,
                seconds=round(time.monotonic() - start, 2),
            )
        )
        print(len(stages), stages[-1], flush=True)
        del pairs
    metrics = validate(nets, [r for r, _ in valid])
    diag = diagnostics(b, jepa, valid)
    example = next(batches(valid, 800))[0][:6]
    for name, net in nets.items():
        save(net, out / f"{name}.pt", len(stages), example)
    result = dict(
        shards=shards,
        width=width,
        seed=seed,
        weight=weight,
        decay=decay,
        device=DEVICE,
        pin=PIN,
        vocab=vocabulary_hash(),
        stats=stats,
        validation=metrics,
        jepa=diag,
        stages=stages,
        hashes=hashes,
    )
    (out / "results.json").write_text(
        json.dumps(result, indent=2, allow_nan=False) + "\n"
    )
    print(stats, metrics, diag)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("out", type=Path)
    p.add_argument("--shards", type=int, default=48)
    p.add_argument("--width", type=int, default=32)
    p.add_argument("--weight", type=float, default=0.5)
    p.add_argument("--decay", type=float, default=0.99)
    p.add_argument("--seed", type=int, default=125)
    run(**vars(p.parse_args()))
