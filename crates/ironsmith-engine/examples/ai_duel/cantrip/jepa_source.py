"""Source-conditioned target estimates on top of the frozen paired JEPA player."""

from collections import Counter
from pathlib import Path
import argparse
import json

import numpy as np
import torch

from jepa_advantage import ranking, summary
from jepa_features import CAST, digest, model, unpack
from jepa_pairwise import Paired, labels, score, swap
from jepa_source_history import adjacent, targets

ACTIVATE = model.LAYOUT["actions"].index("ActivateAbility") + 1
UNKNOWN = (0, 0, 0, 0)
# The role distinguishes a pending action from a permanent or stack object.
OBJECT, SPELL, ABILITY, TRIGGER, PENDING_CAST, PENDING_ACTIVATION = range(1, 7)


def source_key(r, prev, d):
    """Prefer Ask.source. A recent cast may have triggered a different card."""
    if "truth" in r or r["ask"] != "ChooseTarget":
        raise ValueError("invalid target observation")
    j = int(d["ptrs"][0, 0, 3])
    if j != 255:
        if d["kind"][0, j] != 3 or not d["card"][0, j]:
            return UNKNOWN
        nums = d["nums"][0, j]
        role = (
            TRIGGER
            if nums[86]
            else ABILITY if nums[85] else SPELL if nums[84] else OBJECT
        )
        return int(d["card"][0, j]), role, int(d["cats"][0, j, 2]), 0

    previous = adjacent(r, prev)
    if not previous:
        return UNKNOWN
    raw = bytes.fromhex(previous["x"])
    if not 0 <= previous["base"] < raw[4] or raw[0] != 4 or raw[5]:
        raise ValueError("invalid prior action")
    prior = unpack([raw])
    t = raw[3] + previous["base"]
    kind = prior["cats"][0, t, 8]
    j = int(prior["ptrs"][0, t, 0])
    if (
        kind not in (CAST, ACTIVATE)
        or j == 255
        or prior["kind"][0, j] != 3
        or not prior["card"][0, j]
    ):
        return UNKNOWN
    return (
        int(prior["card"][0, j]),
        PENDING_CAST if kind == CAST else PENDING_ACTIVATION,
        int(prior["cats"][0, j, 2]),
        int(round(8 * prior["nums"][0, t, 11])),
    )


def context(r, prev, options):
    """Categorical source, target roles, and visible card attributes on each side."""
    raw = bytes.fromhex(r["x"])
    d = unpack([raw])
    key = source_key(r, prev, d)

    def endpoint(option):
        if not 0 <= option < raw[4]:
            raise ValueError("invalid target")
        t = raw[3] + option
        tok = int(d["cats"][0, t, 7])
        j = int(d["ptrs"][0, t, 0])
        if j == 255:
            return [tok, 0, 0, 0, 0, 0, *([0] * 13)]
        kind = int(d["kind"][0, j])
        nums = d["nums"][0, j]
        if kind == 2:
            return [tok, kind, 0, 1 if nums[18] else 2, 0, 0, *([0] * 13)]
        zone, owner, ctrl = d["cats"][0, j, :3]
        return [
            tok,
            kind,
            zone,
            ctrl,
            owner,
            d["card"][0, j],
            *nums[4:13],
            nums[0],
            nums[1] - nums[69],
            nums[3],
            nums[79],
        ]

    left = endpoint(r["base"])
    return (
        np.asarray([(*key, d["nums"][0, 0, 6])] * len(options), dtype=np.float32),
        np.asarray([[left, endpoint(i)] for i in options], dtype=np.float32),
    )


class TargetMemory:
    """Kernel regression with one vote per training decision and a paired-model prior."""

    def __init__(self, ck):
        self.keys, self.sides, self.features, self.labels = [
            ck[k].numpy() for k in ("keys", "sides", "features", "labels")
        ]
        n = len(self.labels)
        for x, shape in zip(
            (self.keys, self.sides, self.features, self.labels),
            ((n, 5), (n, 2, 19), (n, 114), (n, 2)),
        ):
            if not n or x.shape != shape or not np.isfinite(x).all():
                raise ValueError("invalid memory")
        if (self.labels < 0).any() or (self.labels.sum(1) > 1.000001).any():
            raise ValueError("invalid outcome probabilities")

    def predict(self, prior, x, keys, sides, use_source=True):
        # Compare both directions to the same memory. Each sample has a unit
        # weight ceiling, regardless of how many hidden cards were resampled.
        def kernel(pair, features):
            # Match target kind, zone, controller, owner and number already chosen.
            required = self.keys[:, 4] == keys[:, None, 4]
            if use_source:
                same = (keys[:, None, :4] == self.keys[:, :4]).all(-1)
                required &= (keys[:, None, 0] != 0) & same
            required &= (pair[:, None, :, :5] == self.sides[:, :, :5]).all(axis=(2, 3))
            # A card mismatch costs more than a change to its combat stats.
            identity = (pair[:, None, :, 5] != self.sides[:, :, 5]).sum(2)
            delta = np.abs(pair[:, None, :, 6:] - self.sides[:, :, 6:]).sum((2, 3))
            # Prior, policy, Q and predicted effect differences. A large logit
            # alone cannot remove an otherwise identical tactical precedent.
            dx = np.abs(features[:, None, 104:112] - self.features[:, 104:112])
            distance = identity + 0.5 * delta + np.tanh(dx).mean(2)
            return required * np.exp(-distance)

        fwd = kernel(sides, x)
        rev = kernel(sides[:, ::-1], swap(x))
        norm = np.maximum(1.0, fwd + rev)
        fwd, rev = fwd / norm, rev / norm
        local = fwd @ self.labels + rev @ self.labels[:, ::-1]
        return (prior + local) / (1 + (fwd + rev).sum(1, keepdims=True))


class ContextPlayer(Paired):
    def propose_target(self, r, prev):
        return self.propose(r, prev)

    def __init__(self, paired, path, *, use_source=True):
        super().__init__(paired)
        state = torch.load(path, map_location="cpu", weights_only=True)
        if state["schema"] != 3 or state["paired"] != digest(paired):
            raise ValueError("wrong paired checkpoint")
        self.memory = TargetMemory(state)
        self.use_source = use_source

    def estimates(self, r, options, prev=None):
        if r["ask"] != "ChooseTarget":
            return super().estimates(r, options)
        keys, sides = context(r, prev, options)
        x = self.features.compare(r["x"], r["base"], options)
        return self.memory.predict(
            score(self.model, x), x, keys, sides, self.use_source
        )


def training_data(player, examples):
    rows = [r for r, _ in examples]
    x = np.stack(
        [player.features.compare(r["x"], r["base"], [r["alt"]])[0] for r in rows]
    )
    contexts = [context(r, p, [r["alt"]]) for r, p in examples]
    keys, sides = (np.concatenate(c) for c in zip(*contexts))
    return rows, x, keys, sides


def coverage(keys):
    n = Counter(map(int, keys[:, 1]))
    return dict(
        total=len(keys),
        unknown=n[0],
        pointer=sum(n[i] for i in (OBJECT, SPELL, ABILITY, TRIGGER)),
        cast=n[PENDING_CAST],
        activation=n[PENDING_ACTIVATION],
        distinct=len(set(keys[:, 0]) - {0}),
    )


def train(adv, w, out):
    torch.set_num_threads(1)
    paired = w / "fit/paired.adv2"
    if digest(paired) != json.loads((w / "fit/metrics.json").read_text())["sha256"]:
        raise ValueError("changed paired model")
    player = Paired(paired)
    rows, x, keys, sides = training_data(
        player, list(targets(adv / "pairs", out / "pairs"))
    )
    y, _ = labels(adv / "pairs", w, rows, out)
    dest = out / "target.adv3"
    state = dict(
        schema=3,
        paired=digest(paired),
        keys=torch.from_numpy(keys),
        sides=torch.from_numpy(sides),
        labels=torch.from_numpy(y),
        features=torch.from_numpy(x),
    )
    if dest.exists():
        previous = torch.load(dest, map_location="cpu", weights_only=True)
        if previous.keys() != state.keys() or any(
            (
                not torch.equal(previous[k], v)
                if isinstance(v, torch.Tensor)
                else previous[k] != v
            )
            for k, v in state.items()
        ):
            raise ValueError("changed training inputs")
    else:
        torch.save(state, dest)
    memory = ContextPlayer(paired, dest).memory
    va, z, k, s = training_data(player, list(targets(adv / "more", out / "more")))
    if {r["seed"] for r in rows} & {r["seed"] for r in va}:
        raise ValueError("seed overlap")
    prior = score(player.model, z)
    g = np.asarray([r["gain"] for r in va])
    report = dict(
        sha256=digest(dest),
        paired=digest(paired),
        training=coverage(keys),
        validation=coverage(k),
        metrics={},
    )
    for name, p in (
        ("paired", prior),
        ("masked", memory.predict(prior, z, k, s, False)),
        ("source", memory.predict(prior, z, k, s)),
    ):
        diff = p[:, 0] - p[:, 1]
        report["metrics"][name] = dict(
            rank=ranking(diff, g),
            mse=float(np.mean((diff - g) ** 2)),
            decisions=summary(va, p, player.margin)["all"],
        )
    (out / "fit.json").write_text(json.dumps(report, indent=2, allow_nan=False) + "\n")
    print(report)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("adv", "w", "out"):
        p.add_argument(name, type=Path)
    train(**vars(p.parse_args()))
