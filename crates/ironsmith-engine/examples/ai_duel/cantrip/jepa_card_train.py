"""Fit action-conditioned JEPA on streamed, train-only Cantrip trajectories."""

import argparse
from collections import Counter
from copy import deepcopy
import json
import math
from pathlib import Path
import time

import numpy as np
import torch
from torch.nn import functional as F

from jepa_card_data import EXAMPLE, jobs, source
from jepa_features import digest
from jepa_race import assets
from jepa_transformer import SIZES, CardJEPA, ema, model, objective, text_table
from jepa_worlds import manifest
from network import dataset, PIN


def inputs(shard, ids, seats):
    d = dataset.decode(shard["blob"], shard["offsets"], ids)
    if (d["nums"][:, 1:3, 18].argmax(1) != seats).any():
        raise ValueError("future changed perspective")
    return tuple(torch.from_numpy(d[k]) for k in model.INPUTS)


def batch(shard, rows, rng):
    action = np.stack([rows["action"], rows["base"]], 1).astype(np.int64)
    win = np.stack([rows["winner"], rows["teacher"]], 1)
    x = inputs(shard, rows["state"], rows["seat"])
    current = x[-1].numpy()
    if not np.all((action < 0) | current[np.arange(len(rows))[:, None], action]):
        raise ValueError("illegal training action")
    horizon = rng.integers(0, 2, len(rows))
    dest = np.stack(
        [rows[k][np.arange(len(rows)), horizon] for k in ("future", "reference")], 1
    )
    # Many decisions share one same-seat target. Run the EMA teacher once
    # per distinct future instead of independently for every source prompt.
    indices, first, inv = np.unique(
        dest.flatten(), return_index=True, return_inverse=True
    )
    present = dest >= 0
    ids = indices[indices >= 0]
    if not len(ids):
        # No target will contribute to loss. Avoid an empty encoder batch.
        y = tuple(t[:1] for t in x)
    else:
        seats = rows["seat"][first[indices >= 0] // 2]
        y = inputs(shard, ids, seats)
    remap = np.maximum(inv.reshape(dest.shape) - int(indices[0] < 0), 0)
    return dict(
        x=x,
        y=y,
        index=torch.from_numpy(remap),
        present=torch.from_numpy(present),
        action=torch.from_numpy(action),
        win=torch.from_numpy(win),
        horizon=torch.from_numpy(horizon),
    )


def device_batch(data, device):
    return {
        k: tuple(t.to(device) for t in v) if type(v) == tuple else v.to(device)
        for k, v in data.items()
    }


def files(root, sets, limit=0):
    plan = []
    for i in range(sets):
        folder = root / f"card-data-{i}"
        raw = root / f"card-games-{i}"
        if json.loads((raw / "settings.json").read_text()) != source(root, i):
            raise ValueError("unexpected game archive")
        meta = json.loads((folder / "settings.json").read_text())
        if meta != dict(
            source=digest(raw / "settings.json"),
            packer=digest(Path(__file__).with_name("jepa_card_data.py")),
        ):
            raise ValueError("changed packer")
        report = None if limit else json.loads((folder / "result.json").read_text())
        for j in range(limit or len(jobs(i)) // 8):
            p = folder / f"{j:03}.npz"
            sha = digest(p)
            if report and sha != report["shards"][j]:
                raise ValueError("changed shard")
            plan.append((p, sha))
    if not plan:
        raise ValueError("empty training set")
    return plan


def load(path):
    with np.load(path, allow_pickle=False) as f:
        d = {k: f[k] for k in ("blob", "offsets", "examples")}
    if d["examples"].dtype != EXAMPLE:
        raise ValueError("wrong schema")
    return d


def mix(paths):
    """Join a window of deals without losing the local future links."""
    blob = bytearray()
    offsets, rows = [], []
    index = 0
    for path in paths:
        shard = load(path)
        offsets.append(shard["offsets"][:-1] + len(blob))
        blob.extend(memoryview(shard["blob"]))
        x = shard["examples"]
        for k in ("state", "future", "reference"):
            x[k] += (x[k] >= 0) * index
        rows.append(x)
        index += len(shard["offsets"]) - 1
        del shard
    return dict(
        blob=np.frombuffer(blob, np.uint8),
        offsets=np.concatenate([*offsets, [len(blob)]]),
        examples=np.concatenate(rows),
    )


def batches(shard, n, rng, train, full=False):
    x = shard["examples"]
    if not full:
        x = x[x["fold"] == (0 if train else 2)]
    if train:
        paired = x["base"] != x["action"]
        # Stratified rehearsal keeps rare matched decisions in a minibatch.
        # No labels or examples from outside the training fold enter it.
        x = np.repeat(x, 1 + 5 * paired + 6 * (x["teacher"] != x["winner"]))
        # Minimize padding and maintain a random order between buckets.
        lengths = shard["blob"][shard["offsets"][x["state"]] + 2]
        order = np.argsort(lengths // 24, kind="stable")
        cuts = np.flatnonzero(np.diff(lengths[order] // 24)) + 1
        blocks = []
        tail = []
        for group in np.split(order, cuts):
            rng.shuffle(group)
            stop = len(group) // n * n
            blocks.extend(group[i : i + n] for i in range(0, stop, n))
            tail.append(group[stop:])
        rng.shuffle(blocks)
        x = x[np.concatenate(blocks + tail)]
    for start in range(0, len(x), n):
        rows = x[start : start + n]
        if train and len(rows) < 2:
            break
        yield batch(shard, rows, rng)


def forward(net, target, data, weight):
    out = net(data["x"], data["action"], data["horizon"])
    z = None
    if weight:
        with torch.no_grad():
            z = target(data["y"])[1].float()[data["index"]]
    return out, z


def update(net, target, opt, data, weight):
    opt.zero_grad(set_to_none=True)
    out, z = forward(net, target, data, weight)
    loss = objective(out, data, z, weight)
    loss.backward()
    norm = torch.nn.utils.clip_grad_norm_(net.parameters(), 1.5)
    opt.step()
    if weight:
        ema(net.encoder, target)
    return torch.stack([loss.detach(), norm.detach()])


@torch.no_grad()
def evaluate(net, paths, n, device):
    net.eval()
    rng = np.random.default_rng(92)
    scores = Counter()
    for p, _ in paths:
        for b in batches(load(p), n, rng, False):
            data = device_batch(b, device)
            tokens, z = net.encoder(data["x"])
            act = net.select(tokens, data["action"])
            # Use the same two-horizon average as the live player.
            predictions = [
                net.forecast(
                    z[:, None, :].expand_as(act),
                    act,
                    torch.full_like(data["horizon"][:, None], h),
                )[1].sigmoid()
                for h in (0, 1)
            ]
            a, y = b["action"], b["win"]
            v = net.value(z).flatten().sigmoid().cpu()
            q = torch.stack(predictions).mean(0).cpu()
            if not torch.isfinite(v).all() or not torch.isfinite(q).all():
                raise ValueError("nonfinite validation prediction")
            paired = a[:, 0] != a[:, 1]
            boundary = a[:, 0] < 0
            regular = ~paired
            error = (v - y[:, 1]).square()
            delta = q[:, 0] - q[:, 1]
            actual = y[:, 0] - y[:, 1]
            changed = actual != 0
            for name, m in [("positions", regular), ("boundaries", boundary)]:
                scores[name] += int(m.sum())
                scores[name + "_sq"] += float(error[m].sum())
            scores["pairs"] += int(paired.sum())
            scores["delta_sq"] += float((delta[paired] - actual[paired]).square().sum())
            scores["flips"] += int(changed.sum())
            scores["correct"] += int(((actual * delta) > 0).sum())
            scores["rescues"] += int((actual > 0).sum())
            scores["harms"] += int((actual < 0).sum())
            scores["rescues_found"] += int(((actual > 0) & (delta > 0)).sum())
            scores["harms_avoided"] += int(((actual < 0) & (delta < 0)).sum())

    def rate(a, b):
        return scores[a] / scores[b] if scores[b] else None

    balanced = None
    if scores["rescues"] and scores["harms"]:
        balanced = 0.5 * (
            rate("rescues_found", "rescues") + rate("harms_avoided", "harms")
        )
    return dict(
        **scores,
        balanced_ordering=balanced,
        value_brier=rate("positions_sq", "positions"),
        boundary_brier=rate("boundaries_sq", "boundaries"),
        delta_mse=rate("delta_sq", "pairs"),
        ordering=rate("correct", "flips"),
    )


def save(path, data):
    tmp = path.with_suffix(".tmp")
    torch.save(data, tmp)
    tmp.replace(path)


def train(
    root,
    out,
    size,
    sets,
    epochs,
    seed,
    n,
    device,
    weight,
    full,
    limit,
    steps,
    smoke,
    bulk=0,
    bulk_limit=0,
):
    if n < 2 or epochs < 1 or not 0 <= weight <= 2 or steps < 0 or limit < 0:
        raise ValueError("invalid training configuration")
    torch.set_num_threads(1)
    paths = (
        [(root / "card-mini.npz", digest(root / "card-mini.npz"))]
        if smoke
        else files(root, sets, limit)
    )
    if bulk or bulk_limit:
        from jepa_bulk import verified

        if smoke or sets != 1 or not 1 <= bulk < 16 or bulk_limit < 0:
            raise ValueError("bulk schedules overlap with uniform sets or are invalid")
        for i in range(1, bulk + 1):
            paths.extend(verified(root, i, bulk_limit))
    net = CardJEPA(size, text_table(), seed).to(device)
    target = net.target()
    lr = 0.00032 * math.sqrt(128 / SIZES[size][0])
    opt = torch.optim.AdamW(net.parameters(), lr=lr, weight_decay=0.035, foreach=False)
    cfg = dict(
        schema=1,
        size=size,
        parameters=model.parameters(net),
        seed=seed,
        epochs=epochs,
        batch=n,
        weight=weight,
        full=full,
        limit=limit,
        steps=steps,
        smoke=smoke,
        sets=sets,
        bulk=bulk,
        bulk_limit=bulk_limit,
        pin=PIN,
        assets=assets(),
        table=digest("v125-64.pt"),
        sources={
            name: digest(Path(__file__).with_name(name))
            for name in (
                "jepa_transformer.py",
                "jepa_card_data.py",
                "jepa_deltas.py",
                "jepa_card_train.py",
                "network.py",
            )
        },
        shards=[sha for _, sha in paths],
    )
    manifest(out, cfg)
    history = []
    first = 0
    cursor = 0
    step = 0
    seen = 0
    checkpoint = out / "resume.pt"
    if checkpoint.exists():
        state = torch.load(checkpoint, map_location="cpu", weights_only=True)
        if state["config"] != cfg:
            raise ValueError("wrong training resume")
        net.load_state_dict(state["net"])
        target.load_state_dict(state["target"])
        opt.load_state_dict(state["optimizer"])
        first, cursor, step, seen, history = [
            state[k] for k in ("epoch", "cursor", "step", "seen", "history")
        ]
        del state
    print("training", size, model.parameters(net), device, len(paths), step, flush=True)
    since = time.monotonic()
    counter = seen
    for epoch in range(first, epochs):
        net.train()
        order = np.random.default_rng(seed + epoch).permutation(len(paths))
        windows = [order[j : j + 6] for j in range(0, len(order), 6)]
        for i in range(cursor, len(windows)):
            rng = np.random.default_rng([seed, epoch, i])
            stats = []
            group = mix([paths[int(j)][0] for j in windows[i]])
            rows = group["examples"]
            selected = rows if full else rows[rows["fold"] == 0]
            draws = (
                len(selected)
                + 5 * int((selected["base"] != selected["action"]).sum())
                + 6 * int((selected["teacher"] != selected["winner"]).sum())
            )
            for b, data in enumerate(batches(group, n, rng, True, full)):
                progress = (epoch + (i + b * n / draws) / len(windows)) / epochs
                rate = (
                    lr
                    * min(1, (step + 1) / 200)
                    * (0.55 + 0.45 * math.cos(math.pi * progress))
                )
                for group in opt.param_groups:
                    group["lr"] = rate
                data = device_batch(data, device)
                stats.append(update(net, target, opt, data, weight))
                step += 1
                seen += len(data["win"])
                if step == 1 or step % 100 == 0:
                    values = torch.stack(stats).mean(0).tolist()
                    print(
                        "step",
                        step,
                        seen,
                        values,
                        round((seen - counter) / (time.monotonic() - since), 1),
                        flush=True,
                    )
                if steps and step >= steps:
                    break
            del group
            if stats and not torch.isfinite(torch.stack(stats)).all():
                raise ValueError("nonfinite training loss or gradient")
            if steps and step >= steps:
                break
            if stats:
                print("window", epoch, i + 1, len(windows), step, seen, flush=True)
                save(
                    checkpoint,
                    dict(
                        config=cfg,
                        net=net.state_dict(),
                        target=target.state_dict(),
                        optimizer=opt.state_dict(),
                        epoch=epoch,
                        cursor=i + 1,
                        step=step,
                        seen=seen,
                        history=history,
                    ),
                )
        cursor = 0
        info = dict(
            epoch=epoch + 1, step=step, seen=seen, seconds=time.monotonic() - since
        )
        if not full and not smoke:
            info.update(evaluate(net, paths, n, device))
        history.append(info)
        print(json.dumps(info), flush=True)
        save(out / "model.pt", dict(config=cfg, net=net.state_dict(), history=history))
        if steps and step >= steps:
            break
    (out / "result.json").write_text(
        json.dumps(dict(history=history, sha256=digest(out / "model.pt")), indent=2)
        + "\n"
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--size", choices=SIZES, default="small")
    p.add_argument("--sets", type=int, default=1)
    p.add_argument("--bulk", type=int, default=0)
    p.add_argument("--bulk-limit", type=int, default=0)
    p.add_argument("--epochs", type=int, default=2)
    p.add_argument("--seed", type=int, default=2704)
    p.add_argument("--n", type=int, default=64)
    p.add_argument("--device", choices=("cpu", "mps", "cuda"), default="cpu")
    p.add_argument("--weight", type=float, default=1.0)
    p.add_argument("--full", action="store_true")
    p.add_argument("--smoke", action="store_true")
    p.add_argument("--limit", type=int, default=0)
    p.add_argument("--steps", type=int, default=0)
    train(**vars(p.parse_args()))
