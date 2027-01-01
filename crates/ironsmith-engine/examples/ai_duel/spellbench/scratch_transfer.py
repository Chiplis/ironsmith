"""Attach self-play combat estimates to an Affinity checkpoint."""

from pathlib import Path
import argparse, os
from scratch_effect import Tactical, ContextTactical
from scratch import read, atomic, digest


def transfer(source, n, combat, dest):
    path = source / f"{n}.pt"
    ck = read(path)
    aux = read(combat / "effect.pt")
    assert ck["state"]["cards"] == aux["state"]["cards"]
    assert ck["state"]["done"] == n and "affinity_since" in ck["state"]
    width = aux["state"]["effect_width"]
    ck["state"]["effect_width"] = width
    ck["model"]["effect.weight"] = aux["model"]["effect.weight"]
    (ContextTactical if "context_since" in ck["state"] else Tactical)(
        width
    ).load_state_dict(ck["model"])
    dest.mkdir(exist_ok=False)
    for f in [
        path.name,
        "0.pt",
        "pool.json",
        "actor",
        "pilot.json",
        "validation.jsonl.gz",
    ]:
        os.link(source / f, dest / f)
    cfg = dict(
        source=str(path),
        parent=digest(path),
        combat=digest(combat / "effect.pt"),
        calibration=aux["effect"],
    )
    ck["effect"] = cfg
    ck.pop("optimizer")
    atomic(dest / "config.json", cfg)
    atomic(dest / "effect.pt", ck)
    os.link(dest / "effect.pt", dest / "latest.pt")


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    for k in ["source", "combat", "dest"]:
        p.add_argument(k, type=Path)
    p.add_argument("--n", type=int, required=True)
    transfer(**vars(p.parse_args()))
