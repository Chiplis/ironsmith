"""Learn source-conditioned targeting from public references and own cast history."""

import argparse, json, os, shutil
from pathlib import Path
import torch
from torch import nn
from scratch import Actor, read, atomic, digest


def target_terms(ids, x):
    zone, name, obj, other = ids.unbind(-1)
    # Own most recent decision has the highest token index. Only use an
    # immediately preceding cast if the source is absent during payment.
    prev = (zone == 7) & (x[:, :, 63] < 0.25) & ((x[:, :, 4] + x[:, :, 5]) > 0)
    prior_name = (name * prev.long()).sum(1, keepdim=True)
    source = torch.where(other != 0, name.gather(1, other), prior_name)
    target = x.gather(1, obj[:, :, None].expand(-1, -1, x.size(2)))
    obj_valid = (obj != 0).float() * x[:, :, 7]
    own = target[:, :, 26] * obj_valid
    foe = target[:, :, 27] * obj_valid
    choice = torch.stack([own, foe, x[:, :, 8], x[:, :, 9]], 2)
    mask = (zone == 6) & (source != 0) & (choice.sum(2) > 0)
    return source, choice, mask


class Affinity(Actor):
    def __init__(self):
        super().__init__()
        self.affinity = nn.Embedding(256, 4, padding_idx=0)
        nn.init.zeros_(self.affinity.weight)

    def forward(self, ids, x, phase):
        y, v = super().forward(ids, x, phase)
        source, terms, mask = target_terms(ids, x)
        correction = (self.affinity(source) * terms).sum(2)
        return y + mask.float() * correction, v


def branch(parent, dest, n):
    ck = read(parent / f"{n}.pt")
    assert ck["state"]["done"] == n and n % 1000 == 0
    model = Affinity()
    assert model.load_state_dict(ck["model"], strict=False).missing_keys == [
        "affinity.weight"
    ]
    ck["model"] = model.state_dict()
    ck["state"]["affinity_since"] = n
    ck["state"]["affinity_lr"] = 0.025
    (group,) = ck["optimizer"]["param_groups"]
    assert len(group["params"]) == len(list(Actor().parameters()))
    ck["optimizer"]["param_groups"].append(
        dict(group, lr=0.025, params=[len(group["params"])])
    )
    dest.mkdir(exist_ok=False)
    for f in [
        "actor",
        "pool.json",
        "pilot.json",
        "source.diff",
        "validation.jsonl.gz",
    ] + [f"{i}.pt" for i in range(0, n + 1, 1000)]:
        os.link(parent / f, dest / f)
    for f in Path(__file__).parent.glob("scratch*.py"):
        shutil.copy2(f, dest / f.name)
    cfg = json.loads((parent / "config.json").read_text())
    cfg.update(
        parent=str(parent),
        parent_hash=digest(parent / f"{n}.pt"),
        affinity_since=n,
        affinity_lr=0.025,
        length_buckets=True,
    )
    cfg["hashes"].update(
        {f: digest(dest / f) for f in ["scratch.py", "scratch_affinity.py"]}
    )
    atomic(dest / "config.json", cfg)
    atomic(dest / "latest.pt", ck)
    atomic(dest / "history.json", ck["state"]["history"])


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("parent", type=Path)
    p.add_argument("dest", type=Path)
    p.add_argument("--n", type=int, default=20000)
    branch(**vars(p.parse_args()))
