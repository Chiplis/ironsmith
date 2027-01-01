"""Zero-initialized public action interactions for the post-100k learner."""

from pathlib import Path
import argparse, json
import torch
from torch import nn
from scratch import read, atomic
from scratch_affinity import Affinity, target_terms
from scratch_continue import fork


def public_features(ids, x):
    zone, name, obj, other = ids.unbind(-1)
    state = x[:, 0, :22]
    own = (zone == 2) & (x[:, :, 26] > 0)
    foe = (zone == 2) & (x[:, :, 27] > 0)

    def group(side):
        unit = side & (x[:, :, 35] > 0)
        lands = side & (x[:, :, 36] > 0)
        ready = unit & (x[:, :, 34] == 0)

        def count(mask):
            return mask.float().sum(1) / 6

        power = x[:, :, 42]
        toughness = x[:, :, 43] - x[:, :, 46]

        def high(v):
            return (unit * v).amax(1)

        return torch.stack(
            [
                count(unit),
                count(ready),
                count(lands),
                count(lands & (x[:, :, 34] == 0)),
                count(unit & (x[:, :, 60] > 0)),
                count(unit & (x[:, :, 59] > 0)),
                count(unit & (x[:, :, 48] > 0)),
                count(unit & (x[:, :, 47] > 0)),
                high(power),
                high(toughness),
                (unit * power).sum(1),
                (ready * power).sum(1),
                (unit * toughness).sum(1),
                (unit * power * x[:, :, 60]).sum(1),
            ],
            1,
        )

    hand = zone == 1
    extras = torch.stack(
        [
            (hand * x[:, :, 36]).sum(1) / 7,
            (hand * x[:, :, 35]).sum(1) / 7,
            (zone == 3).float().sum(1) / 3,
        ],
        1,
    )
    context = torch.cat([state, group(own), group(foe), extras], 1)
    source, terms, mask = target_terms(ids, x)
    src = torch.where(mask, source, name)
    pointed = x.gather(1, obj[:, :, None].expand_as(x))
    data = torch.cat(
        [x[:, :, :19], terms, pointed[:, :, 26:62] * (obj != 0)[:, :, None]], 2
    )
    return src, name, context, data


class Context(Affinity):
    def __init__(self):
        super().__init__()
        self.ident = nn.Embedding(256, 16, padding_idx=0)
        self.public = nn.Linear(53, 64)
        self.menu = nn.Linear(59 + 32, 64)
        self.interaction = nn.Sequential(
            nn.SiLU(), nn.Linear(64, 32), nn.SiLU(), nn.Linear(32, 1)
        )
        nn.init.zeros_(self.interaction[-1].weight)
        nn.init.zeros_(self.interaction[-1].bias)

    def forward(self, ids, x, phase):
        y, v = super().forward(ids, x, phase)
        src, name, context, data = public_features(ids, x)
        options = self.menu(torch.cat([data, self.ident(src), self.ident(name)], 2))
        delta = self.interaction(options + self.public(context)[:, None]).squeeze(2)
        return y + delta * (ids[:, :, 0] == 6), v


def branch(parent, dest, n):
    torch.manual_seed(725019)
    fork(parent, dest, n, 1.0)
    ck = read(dest / "latest.pt")
    model = Context()
    diff = model.load_state_dict(ck["model"], strict=False)
    assert not diff.unexpected_keys and all(
        k.startswith(("ident.", "public.", "menu.", "interaction."))
        for k in diff.missing_keys
    )
    old = len(list(Affinity().parameters()))
    groups = ck["optimizer"]["param_groups"]
    assert len(groups) == 2 and groups[1]["params"] == [old - 1]
    rate = 0.0007
    groups.append(
        dict(groups[0], lr=rate, params=list(range(old, len(list(model.parameters())))))
    )
    ck["state"].update(context_since=n, context_lr=rate)
    ck["model"] = model.state_dict()
    cfg = json.loads((dest / "config.json").read_text())
    cfg.update(
        context_since=n,
        context_seed=725019,
        parameters=sum(p.numel() for p in model.parameters()),
        optimizer_rates=[g["lr"] for g in groups],
    )
    atomic(dest / "config.json", cfg)
    atomic(dest / "latest.pt", ck)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("parent", type=Path)
    p.add_argument("dest", type=Path)
    p.add_argument("--n", type=int, default=100000)
    branch(**vars(p.parse_args()))
