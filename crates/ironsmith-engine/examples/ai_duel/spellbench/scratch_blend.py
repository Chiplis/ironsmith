"""Transfer the combat head onto a frozen timing model."""

from pathlib import Path
import argparse, os
from scratch import read, atomic, digest
from scratch_effect import Effect
from scratch_timing import Timing
import torch


class Blend(Timing):
    def __init__(self, width):
        super().__init__()
        self.effect = Effect(width)

    def forward(self, ids, x, phase):
        y, v = super().forward(ids, x, phase)
        diff, yes = self.effect(ids, x)
        return (
            torch.where(
                yes.any(1, keepdim=True) & (ids[:, :, 0] == 6), yes.float() * diff, y
            ),
            v,
        )


def merge(timing, combat, dest):
    t = read(timing / "effect.pt")
    c = read(combat / "effect.pt")
    assert t["state"]["cards"] == c["state"]["cards"]
    width = c["state"]["effect_width"]
    t["state"]["effect_width"] = width
    t["effect"] = c["effect"]
    t["model"]["effect.weight"] = c["model"]["effect.weight"]
    Blend(width).load_state_dict(t["model"])
    dest.mkdir(exist_ok=False)
    for f in [
        "pool.json",
        "actor",
        "pilot.json",
        "0.pt",
        "validation.jsonl.gz",
        str(t["state"]["done"]) + ".pt",
    ]:
        os.link(timing / f, dest / f)
    atomic(
        dest / "config.json",
        dict(timing=digest(timing / "effect.pt"), combat=digest(combat / "effect.pt")),
    )
    atomic(dest / "effect.pt", t)
    os.link(dest / "effect.pt", dest / "latest.pt")


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    for k in ["timing", "combat", "dest"]:
        p.add_argument(k, type=Path)
    merge(**vars(p.parse_args()))
