"""Learn rescue, harm, unchanged and remaining work from visible decisions."""

import argparse
from collections import Counter
import json
from pathlib import Path

import numpy as np
import torch
from torch import nn
from torch.nn import functional as F

from jepa_card_player import CardPlayer, model_path
from jepa_deltas import check_game, jobs, source
from jepa_features import digest, unpack
from jepa_worlds import read
from network import model

FAMILIES = (
    "cast",
    "land",
    "activate",
    "target",
    "may",
    "mode",
    "attack",
    "block",
    "card",
    "pass",
    "number",
)


def public(row, other, actions, raw=None):
    """An explicit input boundary. Never receive the game result in predict()."""
    if "truth" in row or any(k in row for k in ("end", "winner", "seed")):
        raise ValueError("privileged decision input")
    raw = bytes.fromhex(row["x"]) if raw is None else raw
    if not (
        row["actor"] in (0, 1)
        and row["base"] != other
        and all(0 <= j < raw[4] for j in [other, row["base"]])
    ):
        raise ValueError("illegal decision")
    return (raw, row["actor"], row["turn"], row["base"], other, tuple(actions))


@torch.inference_mode()
def features(net, examples):
    # Encode a menu once even if it offers many alternatives.
    index = {}
    ids = []
    slots = []
    meta = []
    for raw, seat, t, base, alt, kinds in examples:
        ids.append(index.setdefault(raw, len(index)))
        slots.append([raw[3] + base, raw[3] + alt])
        actions = [float(a == b) for a in kinds for b in FAMILIES]
        meta.append([min(t / 16, 2), float(seat), raw[4] / 8, *actions])
    d = unpack(list(index))
    if not np.array_equal(d["nums"][ids, 1:3, 18].argmax(1), [r[1] for r in examples]):
        raise ValueError("impact model changed perspective")
    x = tuple(torch.from_numpy(d[k]) for k in model.INPUTS)
    tokens, z = net.encoder(x)
    z = z[ids]
    a = net.select(tokens[ids], torch.tensor(slots))

    def gap(x):
        return (1 - F.cosine_similarity(x[:, 0], x[:, 1], dim=1))[:, None]

    parts = [
        torch.tensor(meta),
        net.value(z).sigmoid(),
        gap(a),
        net.policy(a).squeeze(-1),
    ]
    for h in (0, 1):
        y, q = net.forecast(z[:, None].expand_as(a), a, torch.full((len(a), 1), h))
        q = q.sigmoid()
        parts.extend(
            [q, q[:, 1:] - q[:, :1], gap(y), net.finish(y).sigmoid().squeeze(-1)]
        )
    return torch.cat(parts, dim=1).numpy()


def dataset(root, name, limit):
    folder = root / "card-games-0"
    if json.loads((folder / "settings.json").read_text()) != source(root, 0):
        raise ValueError("wrong uniform corpus")
    path = model_path(root, name)
    cfg = json.loads((path.parent / "settings.json").read_text())
    if cfg["full"] or cfg["steps"] or cfg["smoke"]:
        raise ValueError("impact fitting requires a deck-disjoint model")
    net = CardPlayer(None, path).net
    examples = []
    labels = []
    costs = []
    files = {}
    groups = []
    for i, job in enumerate(jobs(0)[:limit]):
        if job["fold"] != 0:
            continue
        p = folder / f"{i:04}.json.gz"
        files[p.name] = digest(p)
        for g, seed in zip(read(p), job["seeds"], strict=True):
            check_game(g, job, seed)
            for b in g["branches"]:
                if "winner" not in b["end"]:
                    continue
                seat = b["seat"]
                before = g["end"]["winner"] == seat
                after = b["end"]["winner"] == seat
                examples.append(public(b["rows"][0], b["other"], b["actions"]))
                labels.append(
                    0 if after and not before else 1 if before and not after else 2
                )
                costs.append(1 + b["end"]["turn"] - b["turn"])
                groups.append(i)
    x = np.concatenate(
        [features(net, examples[i : i + 64]) for i in range(0, len(examples), 64)]
    )
    return x, np.array(labels), np.array(costs), np.array(groups), files


def network(width):
    return nn.Sequential(
        nn.Linear(width, 32), nn.SiLU(), nn.Dropout(0.1), nn.Linear(32, 4)
    )


def fit(x, y, cost, weights):
    if (
        len(x) < 32
        or not np.isfinite(x).all()
        or not np.isfinite(cost).all()
        or np.any(cost < 1)
    ):
        raise ValueError("insufficient or invalid training data")
    x = torch.tensor(x, dtype=torch.float32)
    y = torch.tensor(y, dtype=torch.long)
    cost = torch.tensor(cost, dtype=torch.float32).log()
    w = torch.tensor(weights, dtype=torch.float32)
    if not torch.isfinite(w).all() or (w <= 0).any():
        raise ValueError("invalid sampling weights")
    w = w / w.mean()
    mu = (w[:, None] * x).mean(0)
    scale = ((x - mu).square() * w[:, None]).mean(0).sqrt().clamp_min(0.04)
    x = ((x - mu) / scale).clamp(-5, 5)
    models = []
    for seed in range(5):
        torch.manual_seed(2832 + seed)
        net = network(x.shape[1])
        opt = torch.optim.AdamW(net.parameters(), lr=0.009, weight_decay=0.08)
        samples = torch.randint(len(x), (len(x),))
        for _ in range(26):
            for idx in samples[torch.randperm(len(samples))].split(128):
                pred = net(x[idx])
                loss = F.cross_entropy(pred[:, :3], y[idx], reduction="none")
                effort = F.smooth_l1_loss(pred[:, 3], cost[idx], reduction="none")
                opt.zero_grad(set_to_none=True)
                ((loss + 0.28 * effort) * w[idx]).mean().backward()
                torch.nn.utils.clip_grad_norm_(net.parameters(), 2.0)
                opt.step()
        models.append(net.state_dict())
    return dict(models=models, mean=mu, scale=scale)


class Impact:
    def __init__(self, state):
        self.mu = state["mean"]
        self.scale = state["scale"]
        self.families = state.get("families")
        self.nets = []
        for weights in state["models"]:
            net = network(len(self.mu))
            net.load_state_dict(weights)
            self.nets.append(net.eval())

    @torch.no_grad()
    def predict(self, x):
        x = ((torch.as_tensor(x, dtype=torch.float32) - self.mu) / self.scale).clamp(
            -5, 5
        )
        outputs = torch.stack([net(x) for net in self.nets])
        p = outputs[:, :, :3].softmax(-1)
        reward = p[:, :, 0] + 0.5 * p[:, :, 1]
        sd = reward.std(0)
        work = outputs[:, :, 3].mean(0).clamp(0, 4).exp()
        priority = (reward.mean(0) + 0.5 * sd) / work
        result = torch.cat(
            [p.mean(0), sd[:, None], work[:, None], priority[:, None]], 1
        ).numpy()
        if not np.isfinite(result).all():
            raise ValueError("nonfinite impact predictions")
        return result


def checkpoint(root, name):
    if not name or Path(name).name != name or name in (".", ".."):
        raise ValueError("expected a local impact checkpoint")
    return root / name / "impact.pt"


def serving(root, cfg):
    """Load only a fitted head for the exact frozen card encoder."""
    path = checkpoint(root, cfg["impact"])
    state = torch.load(path, weights_only=True, map_location="cpu")
    if (
        digest(path) != cfg["impact_sha256"]
        or state["meta"]["checkpoint"] != cfg["transformer_sha256"]
    ):
        raise ValueError("incompatible impact checkpoint")
    return Impact(state)


def action_kind(ask, name):
    if ask == "Priority":
        return {
            "Pass": "pass",
            "ActivateAbility": "activate",
            "PlayLand": "land",
            "CastSpell": "cast",
        }.get(name.split()[0])
    return {
        "DeclareAttackers": "attack",
        "DeclareBlockers": "block",
        "ChooseTarget": "target",
        "ChooseModes": "mode",
        "May": "may",
        "ChooseCards": "card",
    }.get(ask)


def decision(net, head, row, choices, names):
    """Unconditional expected change in win probability at the public root."""
    if (
        row.get("node", 0) != 0
        or choices[0] != row["base"]
        or len(names) != len(choices)
    ):
        raise ValueError("not a live decision")
    kinds = [action_kind(row["ask"], name) for name in names]
    if None in kinds:
        return None
    examples = [
        public(row, c, (kinds[0], k))
        for c, k in zip(choices[1:], kinds[1:], strict=True)
    ]
    probs = head.predict(features(net, examples))[:, :3]
    # On matched deals the expected win delta is P(rescue)-P(harm).
    # The adapter consumes differences. Center on 0.5 to avoid treating
    # this as a prediction of the teacher's absolute win probability.
    score = (0.5 + probs[:, 0] - probs[:, 1]).clip(0, 1)
    return dict(choices=choices, scores=[0.5, *score.tolist()], impact=probs.tolist())


def train(root, out, model_name, limit, extra=None):
    if not 0 < limit <= len(jobs(0)):
        raise ValueError("wrong uniform prefix")
    x, y, c, g, files = dataset(root, model_name, limit)
    weights = np.ones(len(y))
    meta = dict(
        model=model_name,
        checkpoint=digest(model_path(root, model_name)),
        limit=limit,
        sources=files,
        code=digest(__file__),
        base=len(y),
    )
    if extra:
        from jepa_active import training_rows

        xx, yy, cc, ww = training_rows(root, extra, meta["checkpoint"])
        x = np.concatenate([x, xx])
        y = np.r_[y, yy]
        c = np.r_[c, cc]
        weights = np.r_[weights, ww]
        meta["extra"] = digest(extra / "result.json")
        meta["weights"] = dict(
            method="self-normalized inverse propensity by deal",
            effective_active=float(ww.sum()),
            collector=digest(Path(__file__).with_name("jepa_active.py")),
        )
    stats = dict(
        rows=len(y),
        rescues=int((y == 0).sum()),
        harms=int((y == 1).sum()),
        unchanged=int((y == 2).sum()),
        effective=float(weights.sum() ** 2 / (weights**2).sum()),
    )
    state = fit(x, y, c, weights)
    if extra:
        from jepa_acquisition import family_rates

        state["families"] = family_rates(x, y, weights)
        meta["acquisition"] = digest(Path(__file__).with_name("jepa_acquisition.py"))
        stats["families"] = state["families"]
    out.mkdir(parents=True, exist_ok=True)
    dest = out / "impact.pt"
    if dest.exists():
        raise ValueError("impact checkpoint already exists")
    torch.save(dict(meta=meta, **state), dest)
    stats.update(sha256=digest(dest), meta=meta)
    (out / "result.json").write_text(json.dumps(stats, indent=2) + "\n")
    print({k: v for k, v in stats.items() if k != "meta"}, flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--model-name", required=True)
    p.add_argument("--limit", type=int, required=True)
    p.add_argument("--extra", type=Path)
    train(**vars(p.parse_args()))
