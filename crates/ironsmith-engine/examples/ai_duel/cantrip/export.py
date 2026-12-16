"""Produce the default Cantrip architecture, changing only width and FFN."""

import sys
import torch
from network import model, restore


def export(source, destination):
    net = restore(source)
    state = torch.load(source, map_location="cpu", weights_only=True)
    config = model.Config(width=net.config.width, ffn=net.config.ffn)
    expected = model.config_dict(config)
    if {**state["config"], "q_head": False} != expected:
        raise ValueError("nonstandard model")
    state["config"] = expected
    state["net"] = {
        name: v for name, v in state["net"].items() if not name.startswith("q.")
    }
    torch.save(state, destination)
    print(model.parameters(restore(destination)))


if __name__ == "__main__":
    export(*sys.argv[1:])
