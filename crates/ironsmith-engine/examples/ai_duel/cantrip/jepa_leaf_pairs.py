"""Compare two sampled consequences of changing one v115 action.

Use only same-seat boundary views from the training archive. Do not infer
a live label for an error, an early terminal, or a missing observation.
"""

import argparse
import json
from pathlib import Path
import numpy as np
import torch

from jepa_card_player import CardPlayer, visible, model_path
from jepa_card_train import files, load
from jepa_features import digest
from jepa_position import Rater
from jepa_race import RaceRater, assets
from jepa_worlds import manifest


class Leaves:
    def __init__(self, root, name):
        self.position = Rater(root / "position.pt")
        self.race = RaceRater(root / "race.pt")
        self.card = CardPlayer(None, model_path(root, name)).net

    @torch.inference_mode()
    def encode(self, raw, seat):
        inputs = visible(raw, seat)
        _, z = self.card.encoder(inputs)
        logits, latent = [], []
        for rater in (self.position, self.race):
            x = torch.from_numpy(rater.transform(raw))
            for net in rater.nets:
                h = net.body(x)
                logits.append(net.value(h))
                latent.append(h)
        logits.append(self.card.value(z))
        # First 8 columns are four position, three race and one card logit.
        # Each representation is from a frozen network. No target or teacher
        # action is available to the encoder.
        if len(logits) != 8:
            raise ValueError("unexpected checkpoint layout")
        v = torch.cat([*logits, *latent, z], 1)
        if not v.isfinite().all():
            raise ValueError("nonfinite leaf")
        return v.numpy()


def select(examples):
    pairs = examples[examples["action"] != examples["base"]]
    parts = []
    for h in (0, 1):
        left, right = pairs["reference"][:, h], pairs["future"][:, h]
        ok = (left >= 0) & (right >= 0)
        records = pairs[ok]
        # Preserve coincident observations even if hidden outcomes diverge.
        # Their predicted difference must be exactly zero.
        parts.append(
            dict(
                ids=np.column_stack([left[ok], right[ok]]),
                outcome=records["winner"] - records["teacher"],
                seat=records["seat"],
                deal=records["deal"],
                fold=records["fold"],
                depth=np.full(len(records), 1 + 2 * h, np.int8),
            )
        )
    return {k: np.concatenate([p[k] for p in parts]) for k in parts[0]}


def extract(shard, encoder):
    batch = select(shard["examples"])
    states, inv = np.unique(batch.pop("ids").reshape(-1), return_inverse=True)
    if not len(states):
        raise ValueError("no paired decisions")
    slots = inv.reshape(-1, 2)
    seats = np.empty(len(states), np.uint8)
    seats[slots] = batch["seat"][:, None]
    if not np.all(seats[slots] == batch["seat"][:, None]):
        raise ValueError("opposite seats in paired data")
    features = None
    for seat in (0, 1):
        sub = np.flatnonzero(seats == seat)
        offsets = shard["offsets"]
        for start in range(0, len(sub), 64):
            indices = sub[start : start + 64]
            raw = [
                shard["blob"][offsets[i] : offsets[i + 1]].tobytes()
                for i in states[indices]
            ]
            x = encoder.encode(raw, seat)
            if features is None:
                features = np.empty((len(states), x.shape[1]), np.float32)
            features[indices] = x
    return dict(**batch, x=features[slots])


def hashes(root, name):
    return dict(
        model=name,
        assets=assets(),
        position=digest(root / "position.pt"),
        race=digest(root / "race.pt"),
        transformer=digest(model_path(root, name)),
        sources={
            n: digest(Path(__file__).with_name(n))
            for n in (
                "jepa_leaf_pairs.py",
                "jepa_position.py",
                "jepa_race.py",
                "jepa_card_player.py",
                "jepa_transformer.py",
                "jepa_features.py",
                "jepa_card_train.py",
                "network.py",
            )
        },
    )


def collect(root, out, model, limit, start):
    torch.set_num_threads(1)
    if not 0 < start < limit <= 99:
        raise ValueError("invalid shard range")
    paths = files(root, 1, limit)
    cfg = torch.load(model_path(root, model), map_location="cpu", weights_only=True)[
        "config"
    ]
    # The card representation must be frozen before these games. The
    # scheduler groups jobs by seat order. The trainer separately checks
    # unordered matchups across the fit and held-out shard ranges.
    if cfg["shards"] != [sha for _, sha in paths[:start]]:
        raise ValueError("unexpected pretraining data")
    manifest(
        out,
        dict(
            schema=1,
            **hashes(root, model),
            start=start,
            shards=[sha for _, sha in paths],
        ),
    )
    encoder = Leaves(root, model)
    for j in range(start, limit):
        target = out / f"{j:03}.npz"
        if not target.exists():
            data = extract(load(paths[j][0]), encoder)
            tmp = target.with_suffix(".tmp.npz")
            np.savez(tmp, **data)
            tmp.replace(target)
        with np.load(target, allow_pickle=False) as f:
            print(j, len(f["outcome"]), int(np.count_nonzero(f["outcome"])), flush=True)
    (out / "result.json").write_text(
        json.dumps(
            {
                "settings": digest(out / "settings.json"),
                "files": {
                    f"{j:03}.npz": digest(out / f"{j:03}.npz")
                    for j in range(start, limit)
                },
            },
            indent=2,
        )
        + "\n"
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--model", default="cards-medium-8")
    p.add_argument("--limit", type=int, default=34)
    p.add_argument("--start", type=int, default=8)
    collect(**vars(p.parse_args()))
