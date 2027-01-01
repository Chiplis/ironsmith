"""Transfer learned self-play heads onto another frozen parent for evaluation."""

import argparse, os
from pathlib import Path
from scratch import read, actor, atomic, digest
from scratch_effect import Improved
from scratch_keep import Keep


class Combined(Improved, Keep):
    """Improved.forward calls Keep.forward before replacing only combat logits."""


def combine(root, parent, n, dest):
    source = parent / f"{n}.pt"
    ck = read(source)
    hand = read(root / "keep01/effect.pt")
    combat = read(root / "effect01/effect.pt")
    assert ck["state"]["cards"] == hand["state"]["cards"] == combat["state"]["cards"]
    assert hand["keep"]["parent"] == combat["effect"]["parent"]
    ck["state"]["effect_width"] = combat["state"]["effect_width"]
    ck["keep"] = hand["keep"]
    ck["effect"] = combat["effect"]
    ck.pop("optimizer")
    for k in ["hand_delta", "by_lands"]:
        ck["model"][k] = hand["model"][k]
    ck["model"]["effect.weight"] = combat["model"]["effect.weight"]
    model = Combined(ck["state"]["effect_width"])
    model.load_state_dict(ck["model"])
    dest.mkdir(exist_ok=False)
    for f in [
        source.name,
        "0.pt",
        "validation.jsonl.gz",
        "pool.json",
        "pilot.json",
        "actor",
    ]:
        os.link(parent / f, dest / f)
    if n != 12000:
        os.link(parent / "12000.pt", dest / "12000.pt")
    atomic(
        dest / "config.json",
        dict(
            parent=digest(source),
            source=str(source),
            keep=ck["keep"],
            combat=ck["effect"],
        ),
    )
    atomic(dest / "effect.pt", ck)
    os.link(dest / "effect.pt", dest / "latest.pt")
    actor(dest / "effect.pt")


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    for k in ["root", "parent", "dest"]:
        p.add_argument(k, type=Path)
    p.add_argument("--n", type=int, required=True)
    combine(**vars(p.parse_args()))
