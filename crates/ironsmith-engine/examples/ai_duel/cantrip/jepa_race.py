"""Predict future differences between positions from matched v115 games."""

from collections import defaultdict
from copy import deepcopy
from functools import lru_cache
from pathlib import Path
import argparse
import json
import re

import numpy as np
import torch
from torch import nn
from torch.nn import functional as F

from jepa_features import BATTLE, digest, unpack
from jepa_position import Position, Rater, collect, positions, fit as fit_control


@lru_cache(maxsize=1)
def effects():
    # Printed rules for the public card vocabulary. No deck or outcome features.
    names = json.loads(Path("names.json").read_text())
    texts = json.loads(Path("texts.json").read_text())
    patterns = [
        r"(destroy|exile|return) (up to .+? )?target (non|creature|artifact|permanent)",
        r"counter target",
        r"draw (a|two|three|x) cards?|look at the top",
        r"(deals? .* damage to (any target|each opponent|target player)|loses? .* life)",
        r"(create|put) .* (token|counter)",
        r"(whenever|at the beginning of|each time)",
        r"add (\{|one mana|two mana)",
        r"search your library",
        r"(destroy|exile) all",
        r"graveyard",
    ]
    return np.array(
        [
            [bool(re.search(p, text.lower())) for p in patterns]
            for text in [""] + [texts.get(name, "") for name in names]
        ],
        dtype="f",
    )


def race(raw):
    d = unpack(raw)
    n, c = d["nums"], d["cats"]
    card = d["kind"] == 3
    on = card & (c[:, :, 0] == BATTLE)
    land = n[:, :, 8] > 0
    cast = card & (c[:, :, 0] == 2) & (c[:, :, 1] == 1) & ~land
    active = (n[:, 1:3, 18] * n[:, 1:3, 19]).sum(1) > 0
    body = on & (n[:, :, 5] > 0)
    power = (n[:, :, 0] * 8).clip(0, 16) * (1 + n[:, :, 26]) * (1 - n[:, :, 30])
    tough = (n[:, :, 1] * 8).clip(0, 16)
    cost = (n[:, :, 3] * 8).round().clip(0, 15)
    role = effects()[d["card"]]
    ready = n[:, :, 76] == 0
    air = n[:, :, 21] > 0

    def count(mask):
        return mask.sum(1)

    def roles(mask):
        return np.einsum("ij,ijk->ik", mask.astype("f"), role) / 3

    def side(seat):
        mine = c[:, :, 2] == seat
        other = c[:, :, 2] == 3 - seat
        attack = mine & body
        block = other & body
        # If the next turn belongs to the attacker, opposing tapped
        # creatures cannot untap before the attack.
        next_up = active if seat == 2 else ~active
        block = block & (ready | ~next_up[:, None])
        flyers = attack & air
        catch = block & (air | (n[:, :, 29] > 0))

        def excess(army, defense):
            ordered = np.sort(army * power, axis=1)[:, ::-1]
            # A conservative race estimate after the largest threats trade.
            return count(
                ordered * (np.arange(ordered.shape[1]) >= count(defense)[:, None])
            )

        open_damage = np.maximum(excess(flyers, catch), excess(attack, block))
        biggest = (block * tough).max(1)
        tall = attack & (power > biggest[:, None])
        force = count(tall * power)
        vector = (
            np.stack(
                [
                    count(attack & ready),
                    count(attack & ~ready),
                    count(attack & air),
                    count(attack & (n[:, :, 27] > 0)),
                    count(attack & (n[:, :, 25] > 0)),
                    count(attack * n[:, :, 23] * power),
                    count(attack * n[:, :, 28] * power),
                    count(attack * power),
                    count(attack * tough),
                    count(tall),
                    force,
                    open_damage,
                    count(mine & on & land),
                    count(mine & on & ~land),
                    count(mine & on & ~land & ~body),
                    count(mine & on & ~land & (cost >= 3)),
                ],
                1,
            )
            / 5
        )
        return np.column_stack([vector, roles(on & mine & ~land)])

    ours, theirs = side(1), side(2)
    hand = card & (c[:, :, 0] == 2) & (c[:, :, 1] == 1)
    supply = count(on & land & (c[:, :, 2] == 1)) + (hand & land).any(1)
    affordable = cast & (cost <= supply[:, None])
    pressure = cast & (n[:, :, 5] > 0)
    curve = (
        np.stack(
            [
                count(affordable),
                count(pressure & affordable),
                count(pressure * power),
                count(cast * (cost > supply[:, None] + 1)),
                count(cast & (cost == supply[:, None] + 1)),
                count(hand & land) * (supply > 4),
                count(cast * (cost <= 2)),
            ],
            1,
        )
        / 4
    )
    x = np.column_stack(
        [
            positions(raw),
            ours,
            theirs,
            ours - theirs,
            curve,
            roles(cast),
            roles(affordable),
        ]
    )
    if not np.isfinite(x).all():
        raise ValueError("invalid features")
    return x.clip(-4, 4).astype("f")


def rivals(keys):
    """Choose a different deal at the same turn, with the same decks and seat."""
    buckets = defaultdict(list)
    for i, k in enumerate(keys):
        buckets[k].append(i)
    rng = np.random.default_rng(115)
    result = np.full(len(keys), -1, dtype=np.int64)
    for group in buckets.values():
        if len(group) < 2:
            continue
        ids = rng.permutation(group)
        result[ids] = np.roll(ids, 1)
    return torch.from_numpy(result)


def fit(data, mask, seed, epochs):
    x, y, groups, links, rival = data
    torch.manual_seed(seed)
    net = Position(x.size(1))
    teacher = deepcopy(net.body).requires_grad_(False)
    trainer = torch.optim.AdamW(net.parameters(), lr=0.0018, weight_decay=0.03)
    idx = mask.nonzero().flatten()
    for _ in range(epochs):
        for ids in idx[torch.randperm(len(idx))].split(256):
            z = net.body(x[ids])
            scores = net.value(z).squeeze(1)
            loss = F.binary_cross_entropy_with_logits(scores, y[ids])
            other = rival[ids]
            paired = other >= 0
            if not mask[other[paired]].all():
                raise ValueError("cross-split pair")
            paired &= y[ids] != y[other.clamp_min(0)]
            if paired.any():
                diff = scores[paired] - net(x[other[paired]])
                loss = loss + 0.45 * F.binary_cross_entropy_with_logits(
                    diff, y[ids[paired]]
                )
            for j, predictor in enumerate(net.predictors):
                dest = links[ids, j]
                alt = links[other.clamp_min(0), j]
                ok = (other >= 0) & (dest >= 0) & (alt >= 0)
                if ok.any():
                    if not mask[dest[ok]].all() or not mask[alt[ok]].all():
                        raise ValueError("cross-split target")
                    future = teacher(x[dest[ok]]) - teacher(x[alt[ok]])
                    predicted = predictor(z[ok]) - predictor(net.body(x[other[ok]]))
                    loss = (
                        loss
                        + 0.35 * (1 - F.cosine_similarity(predicted, future)).mean()
                    )
            trainer.zero_grad()
            loss.backward()
            nn.utils.clip_grad_norm_(net.parameters(), 2.0)
            trainer.step()
            with torch.no_grad():
                for a, b in zip(teacher.parameters(), net.body.parameters()):
                    a.lerp_(b, 0.025)
    return net.eval().requires_grad_(False)


def assets():
    return {p: digest(p) for p in ("names.json", "texts.json", "v115.json")}


def train(out, count, epochs):
    torch.set_num_threads(1)
    x, y, g, links, keys = collect(count, race, matching=True)
    other = rivals(keys)
    data = x, y, g, links, other
    hold = g % 5 == 0
    ids = hold & (other >= 0) & (y != y[other.clamp_min(0)])
    report = dict(shards=count, states=len(x), width=x.size(1), matched=int(ids.sum()))
    seeds = (711, 712, 713)
    pred = torch.stack([fit(data, ~hold, s, epochs)(x).sigmoid() for s in seeds]).mean(
        0
    )
    report.update(
        brier=float(((pred[hold] - y[hold]) ** 2).mean()),
        accuracy=float(((pred[hold] > 0.5) == (y[hold] > 0.5)).float().mean()),
        ordering=float(
            ((pred[ids] > pred[other[ids]]) == (y[ids] > 0.5)).float().mean()
        ),
    )
    print(report, flush=True)
    # Measure the previous value model on the exact same pairs with the
    # same held-out deck groups. Its full-data checkpoint would leak.
    width = 3 * 34 + 9 + 8
    control_data = x[:, :width], y, g, links
    control = torch.stack(
        [
            fit_control(control_data, ~hold, s, w, 12)(control_data[0]).sigmoid()
            for w in (0.0, 0.4)
            for s in (511, 512)
        ]
    ).mean(0)
    for name, values in (("control", control), ("mix", 0.65 * control + 0.35 * pred)):
        report[name] = dict(
            brier=float(((values[hold] - y[hold]) ** 2).mean()),
            accuracy=float(((values[hold] > 0.5) == (y[hold] > 0.5)).float().mean()),
            ordering=float(
                ((values[ids] > values[other[ids]]) == (y[ids] > 0.5)).float().mean()
            ),
        )
    print(report, flush=True)
    models = [fit(data, torch.ones_like(hold), s, epochs).state_dict() for s in seeds]
    torch.save(
        dict(width=x.size(1), schema=2, assets=assets(), models=models), out / "race.pt"
    )
    report["sha256"] = digest(out / "race.pt")
    (out / "race.json").write_text(json.dumps(report, indent=2) + "\n")


class RaceRater(Rater):
    transform = staticmethod(race)

    def __init__(self, path):
        state = torch.load(path, map_location="cpu", weights_only=True)
        if state["schema"] != 2 or state["assets"] != assets():
            raise ValueError("changed rater inputs")
        self.nets = []
        for model in state["models"]:
            net = Position(state["width"])
            net.load_state_dict(model)
            self.nets.append(net.eval())


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("out", type=Path)
    p.add_argument("--count", type=int, default=192)
    p.add_argument("--epochs", type=int, default=10)
    train(**vars(p.parse_args()))
