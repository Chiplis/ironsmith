"""Resume PPO with the learned combat subpolicy fixed, using a distinct output folder."""

from argparse import ArgumentParser
from pathlib import Path
import json, torch
from scratch import read, atomic, digest, learner
from scratch_continue import fork


def branch(parent, dest, combat, n):
    aux = read(combat)
    ck = read(parent / f"{n}.pt")
    assert (
        "joint_since" in ck["state"] and ck["state"]["cards"] == aux["state"]["cards"]
    )
    model = learner(ck["state"])
    assert list(model.parameters())[-1] is model.effect.weight
    weights = aux["model"]["effect.weight"]
    model.load_state_dict(ck["model"])
    assert weights.shape == model.effect.weight.shape
    ck["model"]["effect.weight"] = weights
    groups = ck["optimizer"]["param_groups"]
    assert groups[-1]["params"] == [len(list(model.parameters())) - 1]
    groups[-1]["lr"] = 0.0
    ck["state"]["joint_lr"] = 0.0
    ck["state"]["fixed_since"] = n
    fork(parent, dest, n, 1.0)
    cfg = json.loads((dest / "config.json").read_text())
    cfg.update(
        fixed_since=n,
        combat_parent=digest(combat),
        optimizer_rates=[g["lr"] for g in groups],
    )
    atomic(dest / "config.json", cfg)
    atomic(dest / "latest.pt", ck)


if __name__ == "__main__":
    p = ArgumentParser()
    for k in ["parent", "dest", "combat"]:
        p.add_argument(k, type=Path)
    p.add_argument("--n", type=int, required=True)
    branch(**vars(p.parse_args()))
