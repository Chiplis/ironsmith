"""Fit three unmodified Cantrip nets on identical batches without staging the full corpus in RAM."""

import gzip, json, hashlib, time, random, sys
from pathlib import Path
from collections import defaultdict
import numpy as np
import torch
from torch.nn import functional as F
from network import model, dataset, PIN, vocabulary_hash, restore
from export import export

WIDTHS = (32, 64, 144)
DEVICE = "mps" if torch.backends.mps.is_available() else "cpu"


def load(i, folder="teacher"):
    f = Path(folder) / f"{i:04}.json.gz"
    while not f.exists():
        time.sleep(2)
    with gzip.open(f) as stream:
        return json.load(stream)


def records(g):
    if g.get("error"):
        return
    p = None
    for r in reversed(g["rows"]):
        if p is None or p["turn"] != r["turn"]:
            future = p or g["end"]
        seat = r["actor"]
        y = 0 if g["winner"] is None else 1 if seat == g["winner"] else -1
        interval = np.subtract(future["life"], r["life"])
        swing = (interval[seat] - interval[1 - seat]) / model.SWING_SCALE
        dead = float(y < 0 and future is g["end"] and future["turn"] <= r["turn"] + 1)
        # A sparse search trajectory may skip a whole turn. Omit that auxiliary label.
        aux = float(future["turn"] <= r["turn"] + 1)
        yield (bytes.fromhex(r["x"]), r, (y, swing, dead, aux))
        p = r


def batch(rows, T):
    enc, rs, labels = zip(*rows)
    raw = np.frombuffer(b"".join(enc), dtype=np.uint8)
    offsets = np.cumsum([0] + list(map(len, enc)))
    d = dataset.decode(raw, offsets, np.arange(len(enc)), tokens=T)
    pi = np.zeros((len(rows), T), np.float32)
    hand = np.full_like(pi, -1.0)
    q = np.full_like(pi, np.nan)
    for j, (x, r, _) in enumerate(rows):
        start = x[3]
        k = x[4]
        if (
            x[0] != 4
            or x[5]
            or start + k != x[2]
            or not d["legal"][j, start : start + k].all()
        ):
            raise ValueError("mask")
        if "visits" in r:
            v = np.asarray(r["visits"], np.float32)
            if len(v) != k or v.sum() <= 0:
                raise ValueError("visits")
            pi[j, start : start + k] = v / v.sum()
            q[j, start : start + k] = r["q"]
        else:
            if not 0 <= r["base"] < k:
                raise ValueError("teacher")
            pi[j, start + r["base"]] = 1.0
        for t, hit in r.get("truth", []):
            if d["kind"][j, t] != 5:
                raise ValueError("belief token")
            hand[j, t] = float(hit)
    return tuple(
        torch.from_numpy(v)
        for v in [
            *(d[k] for k in model.INPUTS),
            pi,
            q,
            hand,
            np.asarray(labels, np.float32),
        ]
    )


def minibatches(rows, seed, n=128):
    groups = defaultdict(list)
    rng = random.Random(seed)
    rng.shuffle(rows)
    for row in rows:
        length = row[0][2]
        groups[max(64, ((length + 31) // 32) * 32)].append(row)
    todo = [
        (group[i : i + n], t)
        for t, group in groups.items()
        for i in range(0, len(group), n)
    ]
    rng.shuffle(todo)
    for items, t in todo:
        yield batch(items, t)


def objective(net, b):
    *x, pi, q, h, y = b
    z = net.train_heads(*x)
    policy = -(pi * z["policy"].log_softmax(1)).sum(1)
    v = (z["value"] - y[:, 0]).square()
    known = (h >= 0).float()
    belief = (
        F.binary_cross_entropy_with_logits(
            z["belief"], h.clamp_min(0), reduction="none"
        )
        * known
    ).sum() / known.sum().clamp_min(1)
    aux = (
        (z["swing"] - y[:, 1]).square()
        + F.binary_cross_entropy_with_logits(z["dead"], y[:, 2], reduction="none")
    ) * y[:, 3]
    mask = q.isfinite().float()
    edge = ((z["q"] - q.nan_to_num()).square() * mask).sum() / mask.sum().clamp_min(1)
    return (policy + v + 0.2 * aux).mean() + 0.5 * (belief + edge), z


def copy_to_device(b):
    return tuple(x.to(DEVICE) for x in b)


@torch.no_grad()
def validate(models, valid):
    stats = {w: torch.zeros(7, device=DEVICE) for w in models}
    for b in minibatches(list(valid), 800):
        x = copy_to_device(b)
        pi, q, h, y = x[-4:]
        known = (h >= 0).float()
        for w, net in models.items():
            net.eval()
            loss, o = objective(net, x)
            guess = o["policy"].argmax(1)
            gold = pi.argmax(1)
            acc = (guess == gold).float()
            stats[w] += torch.stack(
                [
                    loss * len(y),
                    acc.sum(),
                    ((o["value"] - y[:, 0]) * 0.5).square().sum(),
                    known.sum(),
                    ((o["belief"].sigmoid() - h).square() * known).sum(),
                    (gold != x[5].float().argmax(1)).float().sum(),
                    -(pi * o["policy"].log_softmax(1)).sum(),
                ]
            )
    out = {}
    for w, v in stats.items():
        loss, correct, brier, k, belief, _, pl = v.tolist()
        n = len(valid)
        out[w] = dict(
            n=n,
            loss=loss / n,
            accuracy=correct / n,
            value_brier=brier / n,
            belief_brier=belief / max(1, k),
            policy_loss=pl / n,
        )
    return out


def train(shards, experts, sim):
    assert shards % 12 == 0 and shards >= 48
    # Reuse the frozen public card text buffer only. All trainable weights start fresh.
    table = restore("v124.pt").table.numpy()
    nets = {
        w: model.build(
            model.Config(width=w, ffn=w * 4, q_head=True), table, seed=125
        ).to(DEVICE)
        for w in WIDTHS
    }
    opts = {
        w: torch.optim.AdamW(net.parameters(), lr=0.001 * (32 / w) ** 0.5)
        for w, net in nets.items()
    }
    marker = Path("progress.pt")
    start = 0
    ledger = []
    if marker.exists():
        prev = torch.load(marker, map_location="cpu", weights_only=True)
        if prev["settings"] != (shards, experts, sim, PIN, vocabulary_hash()):
            raise ValueError("different run")
        for w in WIDTHS:
            nets[w].load_state_dict(prev["model"][w])
            opts[w].load_state_dict(prev["optimizer"][w])
        ledger = prev["ledger"]
        start = len(ledger)
        del prev

    def step(rows, stage, lr_scale=1.0):
        nonlocal ledger
        digest = hashlib.sha256()
        for encoded, r, y in rows:
            digest.update(encoded)
            digest.update(
                json.dumps(
                    [r.get("visits", r.get("base")), r.get("q"), r.get("truth"), y],
                    separators=(",", ":"),
                ).encode()
            )
        sig = digest.hexdigest()
        if stage < start:
            if sig != ledger[stage]["hash"]:
                raise ValueError("changed data")
            return
        t = time.monotonic()
        running = {w: torch.zeros((), device=DEVICE) for w in WIDTHS}
        for w, net in nets.items():
            net.train()
            opts[w].param_groups[0]["lr"] = 0.001 * (32 / w) ** 0.5 * lr_scale
        for b in minibatches(rows, 125 + stage):
            data = copy_to_device(b)
            for w, net in nets.items():
                opt = opts[w]
                opt.zero_grad(set_to_none=True)
                loss, _ = objective(net, data)
                loss.backward()
                torch.nn.utils.clip_grad_norm_(net.parameters(), 1.0)
                opt.step()
                running[w] += loss.detach() * len(b[0])
        errors = {w: v.item() / len(rows) for w, v in running.items()}
        if not np.isfinite(list(errors.values())).all():
            raise ValueError(errors)
        ledger.append(dict(hash=sig, rows=len(rows), loss=errors))
        torch.save(
            dict(
                settings=(shards, experts, sim, PIN, vocabulary_hash()),
                model={w: n.state_dict() for w, n in nets.items()},
                optimizer={w: o.state_dict() for w, o in opts.items()},
                ledger=ledger,
            ),
            "pending.pt",
        )
        Path("pending.pt").replace(marker)
        print(
            "batch",
            stage,
            len(rows),
            errors,
            round(time.monotonic() - t, 1),
            flush=True,
        )

    print("device", DEVICE, "resume", start, flush=True)
    valid = []
    replay = []
    for stage, offset in enumerate(range(0, shards, 12)):
        chunk = []
        for i in range(offset, offset + 12):
            for g in load(i):
                if i < 48 and g["seed"] % 100 == 5:
                    valid.extend(records(g))
                else:
                    rr = list(records(g))
                    chunk.extend(rr)
                    replay.extend(random.Random(g["seed"]).sample(rr, min(len(rr), 12)))
        step(chunk, stage, 1 if offset < 0.75 * shards else 0.65)
    initial = (
        validate(nets, valid)
        if start <= shards // 12
        else {int(k): v for k, v in json.load(open("initial.json")).items()}
    )
    Path("initial.json").write_text(json.dumps(initial))
    print("teacher", initial, flush=True)
    expertrows = [
        r for i in range(experts) for g in load(i, f"experts{sim}") for r in records(g)
    ]
    if not expertrows:
        raise ValueError("missing expert data")
    for i in range(2):
        step(replay + expertrows * 6, shards // 12 + i, 0.25)
    metrics = validate(nets, valid)
    for w, net in nets.items():
        name = f"v125-{w}"
        torch.save(
            dict(
                net=net.cpu().state_dict(),
                config=model.config_dict(net.config),
                pin=PIN,
                vocab=vocabulary_hash(),
                epoch=len(ledger),
            ),
            name + "-train.pt",
        )
        export(name + "-train.pt", name + ".pt")
        metrics[w]["parameters"] = model.parameters(restore(name + ".pt"))
    result = dict(
        training=sum(r["rows"] for r in ledger[: shards // 12]),
        validation=len(valid),
        expert=len(expertrows),
        replay=len(replay),
        before=initial,
        after=metrics,
        ledger=ledger,
        shards=shards,
        expert_games=experts,
        simulations=4 * sim,
    )
    Path("training.json").write_text(json.dumps(result, indent=2))
    print("refined", metrics, flush=True)


if __name__ == "__main__":
    train(*map(int, sys.argv[1:]))
