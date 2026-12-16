"""Fit a hidden-hand proposal distribution from offline v115 games only."""

import argparse
from functools import lru_cache
import gzip
import json
from pathlib import Path
import re
import numpy as np
import torch
from torch import nn

from jepa_features import BATTLE, digest, unpack
from jepa_race import assets, effects
from volume import draws


@lru_cache(maxsize=1)
def roles():
    texts = json.loads(Path("texts.json").read_text())
    rows = []
    for label in [""] + json.loads(Path("names.json").read_text()):
        text = texts.get(label, "")
        kind = next((s for s in text.splitlines() if s.startswith("Type:")), "")
        symbols = (
            re.findall(r"\{([^}]+)\}", text.splitlines()[0])
            if text.startswith("Mana cost:")
            else []
        )
        cost = sum(int(s) if s.isdigit() else int(s != "X") for s in symbols)
        rows.append(
            [
                "Land" in kind,
                "Creature" in kind,
                "Instant" in kind,
                "Sorcery" in kind,
                "Artifact" in kind,
                "Enchantment" in kind,
                min(cost, 9) / 5,
                not cost,
                cost <= 2,
                cost >= 4,
                sum(bool(set(s) & set("WUBRG")) for s in symbols) / 3,
                "Cycling" in text,
                "Flash" in text,
                "rather than pay" in text,
                "enters tapped" in text,
            ]
        )
    return np.column_stack((np.asarray(rows, dtype="f"), effects()))


def inputs(raw):
    d = unpack(raw)
    c, n, kind, card = d["cats"], d["nums"], d["kind"], d["card"]
    # The open-list pool contains names and remaining copy counts, never
    # their location within the two unknown zones.
    i, j = np.where((kind == 5) & (c[:, :, 1] == 2) & (n[:, :, 1] > 0) & (card > 0))
    names = card[i, j]
    copies = (n[i, j, 0] * 4).round().clip(1, 60)
    total = np.bincount(i, weights=copies, minlength=len(raw))
    opp = 1 + (n[:, 1:3, 18].argmax(1) ^ 1)
    slots = n[np.arange(len(raw)), opp]
    field = (kind == 3) & (c[:, :, 0] == BATTLE) & (c[:, :, 2] == 2)
    land = field & (n[:, :, 8] > 0)
    mana = land.sum(1)
    exposed = ((kind == 3) & (c[:, :, 1] == 2) & (c[:, :, 0] == 2)).sum(1)
    h = (slots[:, 12] * 8).round() - exposed
    frac = (h / np.maximum(1, total)).clip(0.001, 0.95)
    base = -np.log1p(-frac[i]) * copies
    traits = roles()[names]
    turn = n[:, 0, 0] * 16
    ready = (land & (n[:, :, 76] == 0)).sum(1)
    ctx = np.column_stack(
        [
            turn / 12,
            mana / 5,
            ready / 5,
            slots[:, 19],
            h / 6,
            slots[:, 5],
            (turn // 2 - mana).clip(0, 4) / 4,
            slots[:, 0],
            (field & ~land).sum(1) / 5,
            (field * n[:, :, 5] * n[:, :, 0]).sum(1),
            total / 60,
        ]
    )
    mv = traits[:, 6] * 5
    x = np.column_stack(
        [
            traits,
            ctx[i],
            (mana[i] - mv) / 5,
            (ready[i] - mv) / 5,
            mv <= mana[i],
            mv <= ready[i],
            copies / 4,
        ]
    )
    return i, j, names, x.clip(-3, 3).astype("f"), base.astype("f"), h


def network(width):
    return nn.Sequential(
        nn.Linear(width, 32), nn.SiLU(), nn.Linear(32, 16), nn.SiLU(), nn.Linear(16, 1)
    )


def collect(count):
    panel = draws()
    features = []
    targets = []
    rates = []
    folds = []
    ids = set()

    def expand(batch):
        i, j, _, x, rate, h = inputs([bytes.fromhex(r["x"]) for r, _ in batch])
        labels = [dict(r["truth"]) for r, _ in batch]
        valid = h[i] > 0
        y = np.array([labels[k].get(t, -1) for k, t in zip(i, j)], dtype="f")
        if (y[valid] < 0).any():
            raise ValueError("pool label mismatch")
        features.append(x[valid])
        targets.append(y[valid])
        rates.append(rate[valid])
        folds.append(np.array([g for _, g in batch])[i[valid]])

    batch = []
    for k in range(count):
        with gzip.open(f"teacher/{k:04}.json.gz") as stream:
            for game in json.load(stream):
                group = k % len(panel)
                if tuple(game["pair"]) != panel[group] or game["seed"] in ids:
                    raise ValueError("changed offline split")
                ids.add(game["seed"])
                if game["error"]:
                    continue
                first = {}
                for row in game["rows"]:
                    first.setdefault((row["actor"], row["turn"]), row)
                batch.extend((r, group) for r in first.values())
                while len(batch) >= 128:
                    expand(batch[:128])
                    batch = batch[128:]
    if batch:
        expand(batch)
    return tuple(
        torch.from_numpy(np.concatenate(items))
        for items in (features, targets, rates, folds)
    )


def train(out, count, epochs):
    torch.set_num_threads(1)
    x, y, rate, group = collect(count)

    def fit(mask):
        torch.manual_seed(486)
        net = network(x.size(1))
        ids = mask.nonzero().flatten()
        optimizer = torch.optim.AdamW(net.parameters(), lr=0.003, weight_decay=0.02)
        for _ in range(epochs):
            for b in ids[torch.randperm(len(ids))].split(1024):
                p = prob(net(x[b]).flatten(), rate[b])
                loss = nn.functional.binary_cross_entropy(p, y[b])
                optimizer.zero_grad()
                loss.backward()
                optimizer.step()
        return net.eval().requires_grad_(False)

    def prob(w, rate):
        return (1 - torch.exp(-rate * w.clamp(-3, 3).exp())).clamp(1e-6, 1 - 1e-6)

    hold = group % 5 == 0
    control = prob(torch.zeros_like(rate[hold]), rate[hold])
    pred = prob(fit(~hold)(x[hold]).flatten(), rate[hold])
    info = dict(candidates=len(x), held=int(hold.sum()), shards=count)
    for name, p in (("uniform", control), ("learned", pred)):
        info[name] = dict(
            brier=float((p - y[hold]).square().mean()),
            logloss=float(nn.functional.binary_cross_entropy(p, y[hold])),
        )
    print(info, flush=True)
    net = fit(torch.ones_like(hold))
    torch.save(
        dict(schema=1, width=x.size(1), assets=assets(), weights=net.state_dict()),
        out / "hand.pt",
    )
    info["sha256"] = digest(out / "hand.pt")
    (out / "hand.json").write_text(json.dumps(info, indent=2) + "\n")


class Posterior:
    def __init__(self, ck):
        state = torch.load(ck, map_location="cpu", weights_only=True)
        if state["schema"] != 1 or state["assets"] != assets():
            raise ValueError("wrong hand model")
        self.names = [""] + json.loads(Path("names.json").read_text())
        self.net = network(state["width"])
        self.net.load_state_dict(state["weights"])
        self.net.eval()

    @torch.inference_mode()
    def weights(self, row):
        if "truth" in row:
            raise ValueError("hidden labels")
        _, _, names, x, _, h = inputs([bytes.fromhex(row["x"])])
        if h[0] <= 0 or not len(x):
            return {}
        # Temper odds to preserve support for unexpected hands.
        logits = self.net(torch.from_numpy(x)).flatten()
        w = (0.75 * (logits - logits.mean())).clamp(-2, 2).exp()
        return {self.names[i]: round(float(a), 5) for i, a in zip(names, w)}


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("out", type=Path)
    p.add_argument("--count", type=int, default=192)
    p.add_argument("--epochs", type=int, default=6)
    train(**vars(p.parse_args()))
