"""Learn target preferences from alternative endings on identical self-play deals."""
import argparse, gzip, json, os
from pathlib import Path

import numpy as np
import torch
from scratch import atomic, digest, encode, pack, read, actor
from scratch_affinity import target_terms
from scratch_london import London
from scratch_pairs import fingerprint
from scratch_effect import oriented


def target_features(ids, x):
    source, choices, mask = target_terms(ids, x)
    action = ids[:, :, 0] == 6
    valid = ((~action) | mask).all(1, keepdim=True) & mask
    obj = ids[:, :, 2]
    card = x.gather(1, obj.unsqueeze(2).expand(-1, -1, x.shape[-1]))
    power = card[:, :, 42] * 10
    remaining = (card[:, :, 43] - card[:, :, 46]) * 10
    feats = torch.stack([
        power / 3, remaining / 3, card[:, :, 48], card[:, :, 50],
        card[:, :, 52], card[:, :, 53], card[:, :, 34], card[:, :, 60],
        (remaining <= 2.001).float(), (remaining <= 3.001).float(),
    ], 2)
    side = choices[:, :, :2]
    cross = (side.unsqueeze(3) * feats.unsqueeze(2)).flatten(2)
    return source, torch.cat([choices, cross], 2), valid


class TargetLondon(London):
    def __init__(self, width):
        super().__init__(width)
        self.register_buffer("target_coef", torch.zeros(256, 24))

    def forward(self, ids, x, phase):
        y, val = super().forward(ids, x, phase)
        source, features, valid = target_features(ids, x)
        score = (features * self.target_coef[source]).sum(2)
        return y + torch.where(valid, score, 0.), val


def train(source, folder, dest, rounds):
    cfg = json.loads((folder / "config.json").read_text())
    path = source / "effect.pt"
    assert cfg["parent"] == digest(path) and cfg["casts"] == "targets"
    ck = read(path)
    cards = ck["state"]["cards"]
    model = actor(path)
    records = []
    errors = 0
    for i in range(rounds):
        with gzip.open(folder / f"{i:04}.json.gz") as f:
            part = json.load(f)
        errors += len(part["errors"])
        records.extend(part["records"])
    data = []
    for i in range(0, len(records), 64):
        chunk = records[i:i+64]
        rows = [encode(r["obs"], r["hist"], cards) for r in chunk]
        ids, x, phase = pack(rows, "cpu")
        with torch.no_grad():
            logits = model(ids, x, phase)[0]
            src, f, valid = target_features(ids, x)
        for j, (r, row) in enumerate(zip(chunk, rows)):
            assert fingerprint(row) == r["hash"]
            a, b = [row[3] + r[k] for k in ("original", "alternate")]
            assert a != b and valid[j,a] and valid[j,b]
            assert src[j,a] == src[j,b] == cards[r["kind"]]
            assert logits[j,a] >= logits[j,b] - 1e-4
            data.append(((f[j,b]-f[j,a]).numpy(), float(logits[j,b]-logits[j,a])))
    X = np.array([z[0] for z in data], dtype=float)
    margin = np.array([z[1] for z in data])
    y = np.array([oriented(r) for r in records])
    held = np.array([((r["seed"]-cfg["base"])//128)%5 == 0 for r in records])
    names = np.array([r["kind"] for r in records])
    weights = torch.zeros(256, X.shape[1])
    stats = {}
    for name in sorted(set(names)):
        use = names == name
        tr = use & ~held & (y != 0)
        test = use & held & (y != 0)
        w = np.zeros(X.shape[1])
        if tr.sum() >= 10:
            A = X[tr]
            penalty = np.diag([1.]*4 + [4.] * 20)
            for _ in range(20):
                p = 1 / (1 + np.exp(-np.clip(A @ w + margin[tr], -30, 30)))
                grad = A.T @ (p - (y[tr] > 0)) + penalty @ w
                h = A.T @ ((p*(1-p))[:,None]*A) + penalty
                w -= np.linalg.solve(h, grad)
        weights[cards[name]] = torch.tensor(w)
        flip = X @ w + margin > 1e-5
        stats[str(name)] = [int(z.sum()) for z in
            (tr, test, test & flip & (y>0), test & flip & (y<0), held & use & flip)]
    summary = dict(config=cfg, rounds=rounds, errors=errors, alternatives=len(records),
                   heldout="round mod 5 equals zero",
                   fields=["train_changed","test_changed","gained","lost","switched"],
                   totals=np.sum(list(stats.values()),axis=0).tolist(), per_spell=stats)
    print(json.dumps(summary))
    ck["model"]["target_coef"] = weights
    ck["target_fit"] = summary
    dest.mkdir(exist_ok=False)
    for name in ("actor","pool.json","pilot.json","0.pt","validation.jsonl.gz"):
        os.link(source/name,dest/name)
    atomic(dest/"config.json",summary)
    atomic(dest/"effect.pt",ck)
    os.link(dest/"effect.pt",dest/"latest.pt")
    actor(dest/"effect.pt")


if __name__ == "__main__":
    torch.set_num_threads(1)
    p = argparse.ArgumentParser()
    for name in ("source","folder","dest"):
        p.add_argument(name,type=Path)
    p.add_argument("--rounds",type=int,required=True)
    train(**vars(p.parse_args()))
