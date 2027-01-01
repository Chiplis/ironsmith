"""Optional zero-output residual for the existing pure self-play lineage."""

from pathlib import Path
import argparse
import json
import os
import shutil

import torch
from torch import nn


class Combat(nn.Module):
    """Score one creature against the visible opposing battlefield.

    All inputs come from policy tokens. There are no combat labels, predicted
    outcomes, simulated choices, preferred moves, or changes to rewards.
    """

    def __init__(self):
        super().__init__()
        self.pair = nn.Sequential(
            nn.Linear(2 * 26 + 2, 48), nn.SiLU(), nn.Linear(48, 32), nn.SiLU()
        )
        self.decision = nn.Sequential(
            nn.Linear(64 + 26 + 22 + 2, 48), nn.SiLU(), nn.Linear(48, 1)
        )
        nn.init.zeros_(self.decision[-1].weight)
        nn.init.zeros_(self.decision[-1].bias)

    def forward(self, ids, x):
        kind, _, obj, other = ids.unbind(-1)
        actions = (kind == 6).float()
        attack = actions * x[:, :, 15]
        block = actions * x[:, :, 17]
        # Each independent menu has at most one affirmative declaration.
        chosen = attack + block

        def pointed(ref):
            index = (ref * chosen.long()).sum(1)
            return x.gather(1, index[:, None, None].expand(-1, 1, 64))[:, 0]

        candidate = pointed(obj)
        features = torch.cat([x[:, :, 34:48], x[:, :, 48:60]], -1)
        own = candidate[:, 34:60]
        # Separate the particular attacker under consideration from the rest.
        onehot = actions * x[:, :, 17]
        counterpart = (other * onehot.long()).sum(1)
        linked = (
            torch.arange(x.size(1), device=x.device)[None, :] == counterpart[:, None]
        ).float()
        pair = torch.cat(
            [
                features,
                own[:, None].expand_as(features),
                linked[:, :, None],
                x[:, :, 60:61],
            ],
            -1,
        )
        enemies = (kind == 2) & (x[:, :, 27] > 0) & (x[:, :, 35] > 0)
        values = self.pair(pair)
        total = (values * enemies[:, :, None]).sum(1)
        best = values.masked_fill(~enemies[:, :, None], -1e4).amax(1)
        best = torch.where(enemies.any(1)[:, None], best, torch.zeros_like(best))
        context = torch.cat(
            [
                total,
                best,
                own,
                x[:, 0, :22],
                attack.sum(1, keepdim=True),
                block.sum(1, keepdim=True),
            ],
            -1,
        )
        return chosen * self.decision(context)


def branch(source, dest, n):
    from scratch import Actor, read, atomic, digest

    initial = source / f"{n}.pt"
    data = read(initial)
    assert data["state"]["done"] == n and n % 1000 == 0
    assert not any(k.startswith("combat.") for k in data["model"])
    torch.manual_seed(43191)
    net = Actor(combat=True)
    result = net.load_state_dict(data["model"], strict=False)
    assert not result.unexpected_keys and all(
        k.startswith("combat.") for k in result.missing_keys
    )
    # All existing parameters remain in their original order and retain moments.
    (group,) = data["optimizer"]["param_groups"]
    assert len(group["params"]) == len(list(Actor().parameters()))
    group["params"] = list(range(len(list(net.parameters()))))
    data["model"] = net.state_dict()
    data["state"]["combat_since"] = n
    dest.mkdir(parents=True, exist_ok=False)
    for file in [
        "actor",
        "pool.json",
        "pilot.json",
        "source.diff",
        "validation.jsonl.gz",
    ]:
        if (source / file).exists():
            os.link(source / file, dest / file)
    for i in range(0, n + 1, 1000):
        os.link(source / f"{i}.pt", dest / f"{i}.pt")
    for file in ["scratch.py", "scratch_combat.py", "scratch_probes.py"]:
        shutil.copy2(Path(__file__).with_name(file), dest / file)
    cfg = json.loads((source / "config.json").read_text())
    cfg.update(
        parent=str(source),
        parent_hash=digest(initial),
        combat_since=n,
        combat_seed=43191,
        parameters=sum(p.numel() for p in net.parameters()),
    )
    cfg["hashes"].update(
        {
            f: digest(dest / f)
            for f in ["scratch.py", "scratch_combat.py", "scratch_probes.py"]
        }
    )
    atomic(dest / "config.json", cfg)
    atomic(dest / "latest.pt", data)
    atomic(dest / "history.json", data["state"]["history"])


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("parent", type=Path)
    p.add_argument("destination", type=Path)
    p.add_argument("--checkpoint", type=int, required=True)
    args = p.parse_args()
    branch(args.parent, args.destination, args.checkpoint)
