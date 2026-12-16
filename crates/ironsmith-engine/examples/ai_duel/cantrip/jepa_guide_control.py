"""Remove latent prediction from the original guide while preserving all other losses."""

import argparse
import json
from pathlib import Path
import torch

import jepa_position as position
import jepa_race as race
from jepa_features import digest


def compare(reference, state):
    if reference.keys() != state.keys() or any(
        not torch.equal(x, state[k]) for k, x in reference.items()
    ):
        raise ValueError("original fit did not reproduce exactly")


def build(root, out):
    torch.set_num_threads(1)
    original = json.loads((root / "guide-long/settings.json").read_text())
    cfg = original["cfg"]
    for path, expected in cfg["code_sha256"].items():
        if digest(Path(__file__).with_name(path)) != expected:
            raise ValueError("requires the original frozen guide source")
    if any(
        digest(root / f) != cfg[k + "_sha256"]
        for k, f in [
            ("actor", "actor-guide"),
            ("position", "position.pt"),
            ("race", "race.pt"),
        ]
    ) or original["schedule"] != digest(root / "validation/settings.json"):
        raise ValueError("different original assets")
    base, paired = [
        torch.load(root / name, weights_only=True, map_location="cpu")
        for name in ("position.pt", "race.pt")
    ]
    if base["teacher"] != digest("v115.json") or paired["assets"] != race.assets():
        raise ValueError("different teacher files")
    print("loading 192 training groups", flush=True)
    data = position.collect(192)
    if len(data[0]) != 26903:
        raise ValueError("different training corpus")
    mask = torch.ones_like(data[2], dtype=torch.bool)
    for i, weight in enumerate((0.0, 0.0, 0.4, 0.4)):
        seed = 511 + i % 2
        net = position.fit(data, mask, seed, weight, 12)
        compare(base["models"][i], net.state_dict())
        print("matched position", i, flush=True)
    # The two training arms share initialization seeds and minibatch order.
    # Zeroing their future weights therefore duplicates the first two nets.
    base["models"] = base["models"][:2] * 2
    x, y, g, links, keys = position.collect(192, race.race, matching=True)
    if not all(torch.equal(a, b) for a, b in zip((y, g, links), data[1:], strict=True)):
        raise ValueError("mismatched training positions")
    other = race.rivals(keys)
    training = x, y, g, links, other
    ablated = x, y, g, torch.full_like(links, -1), other
    nets = []
    for i, seed in enumerate((711, 712, 713)):
        compare(paired["models"][i], race.fit(training, mask, seed, 10).state_dict())
        print("matched race", i, flush=True)
        # All linked future targets are absent. v115 outcomes and the
        # same-context pairwise win loss remain exactly as in the original.
        nets.append(race.fit(ablated, mask, seed, 10).state_dict())
    paired["models"] = nets
    out.mkdir(parents=True, exist_ok=True)
    if any((out / name).exists() for name in ("position.pt", "race.pt")):
        raise ValueError("control checkpoint already present")
    for name in ("validation", "actor-guide"):
        (out / name).symlink_to((root / name).resolve())
    torch.save(base, out / "position.pt")
    torch.save(paired, out / "race.pt")
    result = dict(
        original=digest(root / "guide-long/settings.json"),
        code=digest(__file__),
        reproduced=7,
        training={str(i): digest("teacher/%04d.json.gz" % i) for i in range(192)},
        control={k: digest(out / k) for k in ("race.pt", "position.pt")},
    )
    (out / "ablation.json").write_text(json.dumps(result, indent=2) + "\n")
    print("control ready", flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("out", type=Path)
    build(**vars(p.parse_args()))
