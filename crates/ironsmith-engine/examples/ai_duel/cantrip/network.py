"""CPU training and inference over the upstream Cantrip Net and compact schema."""

import gzip, json, sys, hashlib, random
from pathlib import Path
import numpy as np
import torch
from torch.nn import functional as F

sys.path.insert(0, str(Path("upstream/ai").resolve()))
from build import PIN, verify

verify()
from cantrip_ai import model, embed, dataset

torch.set_num_threads(1)


def vocabulary_hash():
    return hashlib.sha256(Path("names.json").read_bytes()).hexdigest()


def decode(payload):
    b = bytes.fromhex(payload)
    version, t, n, start, k, cap = b[:6]
    if (
        version != 4
        or cap
        or t not in (32, 64, 128)
        or not 1 < k <= n <= t
        or start + k != n
    ):
        raise ValueError("invalid observation")
    pos = 6 + (k + 7) // 8
    if int.from_bytes(b[6:pos], "little") != (1 << k) - 1:
        raise ValueError("unexpected unsupported option")
    batch = dataset.decode(
        np.frombuffer(b, dtype=np.uint8), np.array([0, len(b)]), np.array([0]), tokens=t
    )
    if (batch["kind"][0, start:n] != 7).any() or (
        (batch["ptrs"] != 255) & (batch["ptrs"] >= n)
    ).any():
        raise ValueError("bad token or pointer")
    return tuple(torch.from_numpy(batch[name][0]) for name in model.INPUTS), start, k


def new():
    names = json.loads(Path("names.json").read_text())
    text = json.loads(Path("texts.json").read_text())
    table, _ = embed.rows(names, known={n: t.replace(n, "~") for n, t in text.items()})
    return model.build(
        model.Config(width=32, ffn=128, layers=4, heads=4, q_head=True), table, seed=124
    )


def restore(path):
    state = torch.load(path, weights_only=True, map_location="cpu")
    if state["pin"] != PIN or state["vocab"] != vocabulary_hash():
        raise ValueError("wrong checkpoint")
    config = model.Config(**state["config"])
    net = model.build(
        config,
        np.zeros((len(json.loads(Path("names.json").read_text())) + 1, 64), np.float32),
    )
    net.load_state_dict(state["net"])
    return net.eval()


def examples(g):
    if g.get("error") or not g["rows"]:
        return
    for i, r in enumerate(g["rows"]):
        x, start, k = decode(r["x"])
        size = len(x[0])
        p = r["actor"]
        y = 0.0 if g["winner"] is None else 1.0 if p == g["winner"] else -1.0
        pi = torch.zeros(size)
        q = torch.full((size,), float("nan"))
        if "visits" in r:
            v = torch.tensor(r["visits"], dtype=torch.float)
            if len(v) != k or v.sum() <= 0:
                raise ValueError("no expert label")
            pi[start : start + k] = v / v.sum()
            q[start : start + k] = torch.tensor(
                [float("nan") if a is None else a for a in r["q"]]
            )
        else:
            if not 0 <= r["base"] < k:
                raise ValueError("invalid teacher")
            pi[start + r["base"]] = 1.0
        belief = torch.full((size,), -1.0)
        for j, hit in r.get("truth", []):
            if x[0][j] != 5:
                raise ValueError("belief outside card pool")
            belief[j] = float(hit)
        nxt = next((v for v in g["rows"][i + 1 :] if v["turn"] > r["turn"]), None)
        future = nxt or g.get("end")
        swing = dead = 0.0
        if future:
            swing = (
                (future["life"][p] - r["life"][p])
                - (future["life"][1 - p] - r["life"][1 - p])
            ) / 10
            dead = float(nxt is None and y == -1 and future["turn"] <= r["turn"] + 1)
        yield (
            *x,
            pi,
            q,
            belief,
            torch.tensor([y, swing, dead, float(future is not None)]),
        )


def read(folder):
    for f in sorted(Path(folder).glob("*.json.gz")):
        yield from json.load(gzip.open(f))


def batches(data, rng, n=48):
    work = []
    for length in (32, 64, 128):
        group = [r for r in data if len(r[0]) == length]
        rng.shuffle(group)
        work.extend(group[i : i + n] for i in range(0, len(group), n))
    rng.shuffle(work)
    for batch in work:
        yield tuple(torch.stack(z) for z in zip(*batch))


def loss(net, b):
    *x, pi, q, h, y = b
    z = net.train_heads(*x)
    policy = -(pi * z["policy"].log_softmax(1)).sum(1).mean()
    v = F.mse_loss(z["value"], y[:, 0])
    take = h >= 0
    belief = (
        F.binary_cross_entropy_with_logits(z["belief"][take], h[take])
        if take.any()
        else 0.0
    )
    aux = (
        (z["swing"] - y[:, 1]).square()
        + F.binary_cross_entropy_with_logits(z["dead"], y[:, 2], reduction="none")
    ) * y[:, 3]
    mask = q.isfinite()
    qloss = F.mse_loss(z["q"][mask], q[mask]) if mask.any() else 0.0
    return policy + v + 0.2 * aux.mean() + 0.5 * belief + 0.5 * qloss, z


@torch.no_grad()
def evaluate(net, data):
    totals = np.zeros(6)
    net.eval()
    for b in batches(data, random.Random(3)):
        error, z = loss(net, b)
        pi, q, h, y = b[-4:]
        mask = h >= 0
        totals += np.array(
            [
                len(y),
                error.item() * len(y),
                (z["policy"].argmax(1) == pi.argmax(1)).sum().item(),
                ((z["value"] - y[:, 0]) * 0.5).square().sum().item(),
                mask.sum().item(),
                (z["belief"][mask].sigmoid() - h[mask]).square().sum().item(),
            ]
        )
    n, err, hits, val, k, bel = totals
    return dict(
        n=int(n),
        loss=err / n,
        accuracy=hits / n,
        value_brier=val / n,
        belief_brier=bel / max(1, k),
    )


def fit(out, start=None, epochs=4):
    rng = random.Random(124)
    net = restore(start) if start else new()
    training = []
    valid = []
    seen = set()
    for g in read("teacher"):
        if g["seed"] in seen:
            raise ValueError("reused seed")
        seen.add(g["seed"])
        (valid if g["seed"] % 100 == 5 else training).extend(examples(g))
    experts = []
    if start:
        for g in read("experts"):
            if g["seed"] in seen:
                raise ValueError("overlap")
            seen.add(g["seed"])
            experts.extend(examples(g))
        if not experts:
            raise ValueError("missing expert rows")
    print(
        json.dumps(
            dict(
                parameters=model.parameters(net),
                train=len(training),
                valid=len(valid),
                search=len(experts),
                before=evaluate(net, valid),
            )
        ),
        flush=True,
    )
    opt = torch.optim.AdamW(net.parameters(), lr=0.0002 if start else 0.001)
    best = float("inf")
    for epoch in range(epochs):
        net.train()
        data = (
            training
            if not experts
            else rng.sample(training, min(len(training), max(512, len(experts) * 4)))
            + experts * 3
        )
        for b in batches(data, rng):
            opt.zero_grad(set_to_none=True)
            err, _ = loss(net, b)
            if not torch.isfinite(err):
                raise ValueError("invalid loss")
            err.backward()
            torch.nn.utils.clip_grad_norm_(net.parameters(), 1.0)
            opt.step()
        metrics = evaluate(net, valid)
        print(json.dumps(dict(epoch=epoch, **metrics)), flush=True)
        if metrics["loss"] < best:
            best = metrics["loss"]
            torch.save(
                dict(
                    net=net.state_dict(),
                    config=model.config_dict(net.config),
                    pin=PIN,
                    vocab=vocabulary_hash(),
                    epoch=epoch,
                ),
                out,
            )


if __name__ == "__main__":
    fit(*sys.argv[1:])
