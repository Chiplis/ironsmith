"""Initialize joint PPO from the independently learned combat and main policies."""

from pathlib import Path
import argparse, json
from scratch import read, atomic, digest, learner
from scratch_continue import fork


def branch(parent, dest, combat, n):
    ck = read(parent / f"{n}.pt")
    aux = read(combat)
    assert ck["state"]["cards"] == aux["state"]["cards"]
    assert (
        aux["state"]["done"] < n and "effect" in aux and "context_since" in ck["state"]
    )
    ck["state"].update(
        joint_since=n, joint_lr=0.0003, joint_width=aux["state"]["effect_width"]
    )
    ck["model"]["effect.weight"] = aux["model"]["effect.weight"]
    model = learner(ck["state"])
    model.load_state_dict(ck["model"])
    params = list(model.parameters())
    assert params[-1] is model.effect.weight
    groups = ck["optimizer"]["param_groups"]
    assert sum((g["params"] for g in groups), []) == list(range(len(params) - 1))
    groups.append(dict(groups[0], lr=ck["state"]["joint_lr"], params=[len(params) - 1]))
    fork(parent, dest, n, 1.0)
    config = json.loads((dest / "config.json").read_text())
    config.update(
        combat_parent=digest(combat),
        joint_since=n,
        parameters=sum(p.numel() for p in params),
        optimizer_rates=[g["lr"] for g in groups],
    )
    atomic(dest / "config.json", config)
    atomic(dest / "latest.pt", ck)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    for k in ["parent", "dest", "combat"]:
        p.add_argument(k, type=Path)
    p.add_argument("--n", type=int, required=True)
    branch(**vars(p.parse_args()))
