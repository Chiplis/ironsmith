"""A JEPA value network with a shared card encoder and context-dependent pooling."""

import argparse
from copy import deepcopy
from pathlib import Path
import json

import numpy as np
import torch
from torch import nn
from torch.nn import functional as F

from jepa_features import BATTLE, digest, unpack
from jepa_position import Rater, collect, positions
from jepa_race import assets, effects, rivals


class Cards:
    """Collect ragged sets without a maximum board or hand size.

    Features are public permanents and the acting player's own hand.
    Never embed a pool identity or a match, player or deck identifier.
    """

    def __init__(self):
        self.items = []
        self.counts = []

    def add(self, raw):
        d = unpack(raw)
        n, c = d["nums"], d["cats"]
        obj = d["kind"] == 3
        field = obj & (c[:, :, 0] == BATTLE)
        hand = obj & (c[:, :, 0] == 2) & (c[:, :, 1] == 1)
        own = field & (c[:, :, 2] == 1)
        enemy = field & (c[:, :, 2] == 2)
        include = own | enemy | hand
        self.counts.extend(include.sum(1))
        i, j = np.nonzero(include)
        v = n[i, j]
        # Shared features can still distinguish ready sources, creatures
        # with printed abilities, and cards waiting for sufficient mana.
        mana = (own & (n[:, :, 8] > 0)).sum(1)
        sources = mana + (hand & (n[:, :, 8] > 0)).any(1)
        affordable = hand[i, j] & (8 * v[:, 3] <= sources[i])
        role = np.stack([own[i, j], enemy[i, j], hand[i, j]], axis=1)
        features = np.column_stack(
            [
                role,
                affordable,
                v[:, :13],
                v[:, 21:35],
                v[:, 69:80],
                effects()[d["card"][i, j]],
            ]
        )
        if not np.isfinite(features).all():
            raise ValueError("invalid card features")
        self.items.append(features.clip(-4, 4).astype("f"))
        return positions(raw)

    def pack(self):
        counts = np.asarray(self.counts, dtype=np.int64)
        vectors = np.concatenate(self.items)
        # Index zero is a masked slot. Padding indices are cheap and the
        # card network sees only cards that actually occur in this batch.
        indices = np.zeros((len(counts), max(1, int(counts.max()))), dtype=np.int64)
        indices[np.arange(indices.shape[1]) < counts[:, None]] = np.arange(
            1, len(vectors) + 1
        )
        return torch.from_numpy(indices), torch.from_numpy(vectors)


class TableEncoder(nn.Module):
    def __init__(self, summary, width):
        super().__init__()
        self.context = nn.Sequential(nn.Linear(summary, 48), nn.SiLU())
        self.query = nn.Linear(48, 16)
        self.card = nn.Sequential(nn.Linear(width, 32), nn.SiLU(), nn.Linear(32, 32))
        self.fuse = nn.Sequential(
            nn.Linear(48 + 3 * 16, 64), nn.SiLU(), nn.Linear(64, 32), nn.LayerNorm(32)
        )

    def forward(self, summary, indices, cards):
        context = self.context(summary)
        batch, col = (indices > 0).nonzero(as_tuple=True)
        x = cards[indices[batch, col] - 1]
        key, value = self.card(x).chunk(2, dim=1)
        gate = (key * self.query(context)[batch]).sum(1, keepdim=True).sigmoid()
        tagged = (gate * value).unsqueeze(1) * x[:, :3, None]
        # Sum, rather than taking the mean, so two creatures with the
        # same stats retain the extra contribution of the second copy.
        pool = context.new_zeros((len(context), 3, 16))
        pool.index_add_(0, batch, tagged)
        return self.fuse(torch.cat([context, pool.flatten(1) / 3], 1))


class TableValue(nn.Module):
    def __init__(self, summary, width):
        super().__init__()
        self.body = TableEncoder(summary, width)
        self.predictors = nn.ModuleList(
            [
                nn.Sequential(nn.Linear(32, 48), nn.SiLU(), nn.Linear(48, 32))
                for _ in (2, 4)
            ]
        )
        self.win = nn.Linear(32, 1)

    def forward(self, x):
        return self.win(self.body(*x)).squeeze(1)


def fit(data, mask, seed, epochs, weight=0.35):
    torch.manual_seed(seed)
    x, y, _, links, indices, cards, rivals_at_turn = data
    model = TableValue(x.size(1), cards.size(1))
    target = deepcopy(model.body).requires_grad_(False)
    opt = torch.optim.AdamW(model.parameters(), lr=0.0015, weight_decay=0.03)
    train = mask.nonzero().flatten()
    for _ in range(epochs):
        for ids in train[torch.randperm(len(train))].split(256):
            z = model.body(x[ids], indices[ids], cards)
            logits = model.win(z).flatten()
            loss = F.binary_cross_entropy_with_logits(logits, y[ids])
            # Compare different deals on the same turn with the same
            # matchup, for which the winner changed. The model never sees
            # these matching keys at deployment.
            r = rivals_at_turn[ids]
            valid = (r >= 0) & (y[ids] != y[r.clamp_min(0)])
            if valid.any():
                rival = r[valid]
                if not mask[rival].all():
                    raise ValueError("rival outside training split")
                baseline = model((x[rival], indices[rival], cards))
                loss = loss + 0.24 * F.binary_cross_entropy_with_logits(
                    logits[valid] - baseline, y[ids[valid]]
                )
            for j, head in enumerate(model.predictors):
                dest = links[ids, j]
                ok = dest >= 0
                if weight and ok.any():
                    future = dest[ok]
                    if not mask[future].all():
                        raise ValueError("target outside training split")
                    expected = target(x[future], indices[future], cards)
                    loss = (
                        loss
                        + weight
                        * (1 - F.cosine_similarity(head(z[ok]), expected)).mean()
                    )
            opt.zero_grad()
            loss.backward()
            nn.utils.clip_grad_norm_(model.parameters(), 2.0)
            opt.step()
            with torch.no_grad():
                for a, b in zip(target.parameters(), model.body.parameters()):
                    a.lerp_(b, 0.025)
    return model.eval().requires_grad_(False)


def train(out, count, epochs):
    torch.set_num_threads(1)
    table = Cards()
    x, y, groups, links, keys = collect(count, table.add, matching=True)
    indices, cards = table.pack()
    del table
    other = rivals(keys)
    data = x, y, groups, links, indices, cards, other
    hold = groups % 5 == 0
    paired = hold & (other >= 0) & (y != y[other.clamp_min(0)])
    report = dict(
        shards=count,
        epochs=epochs,
        states=len(x),
        cards=len(cards),
        matched=int(paired.sum()),
    )
    print(report, flush=True)

    def evaluate(model):
        return torch.cat(
            [
                model((x[i : i + 512], indices[i : i + 512], cards)).sigmoid()
                for i in range(0, len(x), 512)
            ]
        )

    seeds = (811, 812)
    for label, weight in (("scalar", 0.0), ("jepa", 0.35)):
        predictions = [
            evaluate(fit(data, ~hold, seed, epochs, weight)) for seed in seeds
        ]
        p = torch.stack(predictions).mean(0)
        report[label] = dict(
            brier=float(((p[hold] - y[hold]) ** 2).mean()),
            accuracy=float(((p[hold] > 0.5) == (y[hold] > 0.5)).float().mean()),
            ordering=float(
                ((p[paired] > p[other[paired]]) == (y[paired] > 0.5)).float().mean()
            ),
        )
        print(label, report[label], flush=True)
    models = [
        fit(data, torch.ones_like(hold), seed, epochs).state_dict() for seed in seeds
    ]
    torch.save(
        dict(
            schema=1,
            assets=assets(),
            summary=x.size(1),
            width=cards.size(1),
            models=models,
        ),
        out / "table.pt",
    )
    report["sha256"] = digest(out / "table.pt")
    (out / "table.json").write_text(json.dumps(report, indent=2) + "\n")
    print(report["sha256"], flush=True)


class TableRater(Rater):
    def __init__(self, path):
        state = torch.load(path, map_location="cpu", weights_only=True)
        if state["schema"] != 1 or state["assets"] != assets():
            raise ValueError("wrong table evaluator")
        self.nets = []
        for params in state["models"]:
            net = TableValue(state["summary"], state["width"])
            net.load_state_dict(params)
            self.nets.append(net.eval())

    @staticmethod
    def transform(raw):
        cards = Cards()
        summary = torch.from_numpy(cards.add(raw))
        return (summary, *cards.pack())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--count", type=int, default=192)
    parser.add_argument("--epochs", type=int, default=10)
    train(**vars(parser.parse_args()))
