"""Compare cast-now and pass outcomes using only legal decisions from paired self-play."""

from pathlib import Path
import argparse, json, gzip, os
import torch
from torch import nn
import numpy as np
from scratch import read, atomic, digest, encode, pack
from scratch_effect import fit, oriented
from scratch_pairs import fingerprint
from scratch_affinity import Affinity


def context(ids, x):
    zone = ids[:, :, 0]
    field = (zone == 2) & (x[:, :, 35] > 0)
    mine = field & (x[:, :, 26] > 0)
    enemy = field & (x[:, :, 27] > 0)

    def exists(mask):
        return mask.any(1).float()

    def power(mask):
        return (x[:, :, 42] * mask).sum(1)

    s = x[:, 0]
    return torch.stack(
        [
            s[:, 0],
            s[:, 2],
            s[:, 12],
            s[:, 3],
            s[:, 13],
            exists(mine),
            exists(enemy),
            power(mine),
            power(enemy),
            exists(zone == 3),
            exists(mine & (x[:, :, 60] > 0)),
            exists(enemy & (x[:, :, 60] > 0)),
            exists(enemy & (x[:, :, 34] == 0)),
            exists(mine & (x[:, :, 34] == 0)),
        ],
        1,
    )


class Timing(Affinity):
    def __init__(self):
        super().__init__()
        self.register_buffer("timing", torch.zeros(256, 15))

    def forward(self, ids, x, phase):
        y, v = super().forward(ids, x, phase)
        zone, name, _, _ = ids.unbind(-1)
        mask = (zone == 6) & (x[:, :, 0] > 0)
        passing = mask.gather(1, y.argmax(1, keepdim=True))
        instant = (zone == 6) & ((x[:, :, 4] + x[:, :, 5]) > 0) & (x[:, :, 37] > 0)
        w = self.timing[name]
        delta = w[:, :, 0] + (w[:, :, 1:] * context(ids, x)[:, None, :]).sum(2)
        # Leave a tie or a non-pass choice unchanged. Only rank the studied
        # alternatives against a pass when the base actor prefers passing.
        return (
            torch.where(
                passing & instant & (delta > 0),
                y.max(1, keepdim=True).values + delta,
                y,
            ),
            v,
        )


def train(source, folder, dest, rounds, n):
    path = source / f"{n}.pt"
    ck = read(path)
    cfg = json.loads((folder / "config.json").read_text())
    assert cfg["casts"] and digest(source / f"{cfg['checkpoint']}.pt") == cfg["parent"]
    cards = ck["state"]["cards"]
    records = []
    for i in range(rounds):
        with gzip.open(folder / f"{i:04}.json.gz") as f:
            group = json.load(f)
        assert not group["errors"]
        records.extend(group["records"])
    xs = []
    for i in range(0, len(records), 128):
        rows = []
        for z in records[i : i + 128]:
            row = encode(z["obs"], z["hist"], cards)
            assert fingerprint(row) == z["hash"]
            slot = row[3] + z["alternate"]
            assert row[0][slot, 1] == cards[z["kind"]] and row[1][slot, 37]
            assert row[1][row[3] + z["original"], 0]
            rows.append(row)
        ids, x, _ = pack(rows, "cpu")
        xs.append(context(ids, x).numpy())
    X = np.vstack(xs)
    y = np.array([oriented(z) for z in records])
    held = np.array([((z["seed"] - cfg["base"]) // 128) % 5 == 0 for z in records])
    model = Timing()
    assert model.load_state_dict(ck["model"], strict=False).missing_keys == ["timing"]
    stats = {}
    for name in sorted(set(r["kind"] for r in records)):
        use = np.array([z["kind"] == name for z in records])
        tr = use & ~held
        val = use & held
        w = fit(X[tr], y[tr], reg=3.0)
        model.timing[cards[name]] = torch.tensor(w)
        pred = X @ w[1:] + w[0] > 0
        stats[name] = dict(
            train=int(tr.sum()),
            gains=int((tr & (y > 0)).sum()),
            losses=int((tr & (y < 0)).sum()),
            test=int(val.sum()),
            changes=int((val & (y != 0)).sum()),
            net=int(y[val & pred].sum()),
            cast=int((val & pred).sum()),
        )
    cfg.update(
        stats=stats,
        rounds=rounds,
        source=str(path),
        base_hash=digest(path),
        regularization=3.0,
        split="every fifth batch held out",
    )
    print(json.dumps(stats), flush=True)
    dest.mkdir(exist_ok=False)
    for f in [
        path.name,
        "pool.json",
        "actor",
        "pilot.json",
        "0.pt",
        "validation.jsonl.gz",
    ]:
        os.link(source / f, dest / f)
    ck.pop("optimizer")
    ck["timing_fit"] = cfg
    ck["model"] = model.state_dict()
    atomic(dest / "config.json", cfg)
    atomic(dest / "effect.pt", ck)
    os.link(dest / "effect.pt", dest / "latest.pt")


if __name__ == "__main__":
    torch.set_num_threads(1)
    p = argparse.ArgumentParser()
    for k in ["source", "folder", "dest"]:
        p.add_argument(k, type=Path)
    p.add_argument("--rounds", type=int, default=32)
    p.add_argument("--n", type=int, default=25000)
    train(**vars(p.parse_args()))
