"""Export frozen guide-long value heads for the offline Rust/WebAssembly opponent.

Run in the training directory with names.json, texts.json and v115.json.
The output has a fixed little-endian f32 layout followed by a JSON role map.
"""

import argparse
import hashlib
import json
from pathlib import Path

import torch

from jepa_position import Rater
from jepa_race import RaceRater, effects


@torch.inference_mode()
def export(root, output):
    settings = json.loads((root / "guide-long/settings.json").read_text())["cfg"]
    for path in (root / "position.pt", root / "race.pt", Path("texts.json")):
        if (
            hashlib.sha256(path.read_bytes()).hexdigest()
            != settings[path.stem + "_sha256"]
        ):
            raise ValueError(f"checkpoint mismatch in {path}")
    models = [Rater(root / "position.pt"), RaceRater(root / "race.pt")]
    buf = bytearray(b"ISGUIDE1")
    for rater, width, count in zip(models, [119, 224], [4, 3]):
        if len(rater.nets) != count:
            raise ValueError("unexpected ensemble")
        for net in rater.nets:
            if net.body[0].in_features != width or net.body[3].eps != 1e-5:
                raise ValueError("unexpected value head")
            for layer in (net.body[0], net.body[2], net.body[3], net.value):
                for param in (layer.weight, layer.bias):
                    buf.extend(param.numpy().astype("<f4").tobytes())
            # Deterministic probes also exercise the bias and normalization.
            x = torch.arange(width)
            probes = torch.stack([torch.zeros(width), (x % 17 - 7) / 8])
            buf.extend(net(probes).sigmoid().numpy().astype("<f4").tobytes())
    names = json.loads(Path("names.json").read_text())
    roles = {
        name: sum(int(bit) << i for i, bit in enumerate(row))
        for name, row in zip(names, effects()[1:], strict=True)
        if row.any()
    }
    buf.extend(json.dumps(roles, sort_keys=True, separators=(",", ":")).encode())
    output.write_bytes(buf)
    print(len(buf), hashlib.sha256(buf).hexdigest())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("output", type=Path)
    torch.set_num_threads(1)
    export(**vars(parser.parse_args()))
