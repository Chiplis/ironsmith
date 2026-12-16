"""Predict the joint outcomes of two continuations on the same sampled deal."""

from copy import deepcopy
import math
import torch
from torch import nn
from torch.nn import functional as F

from jepa_position import Rater
from jepa_race import RaceRater


class Guide:
    """The same seven frozen heads used by guide-long. Input is race(raw)."""

    def __init__(self, root):
        self.position = Rater(root / "position.pt").nets
        self.race = RaceRater(root / "race.pt").nets
        self.width = self.position[0].body[0].in_features
        if (len(self.position), len(self.race)) != (4, 3):
            raise ValueError("wrong guide ensemble")

    @torch.no_grad()
    def __call__(self, x):
        first = torch.stack(
            [m(x[:, : self.width]).sigmoid() for m in self.position]
        ).mean(0)
        second = torch.stack([m(x).sigmoid() for m in self.race]).mean(0)
        return 0.65 * first + 0.35 * second


class Joint(nn.Module):
    """Order is neither wins, only left wins, only right wins, both win."""

    def __init__(self, width, hidden=32):
        super().__init__()
        self.body = nn.Sequential(
            nn.Linear(width, 96), nn.SiLU(), nn.Linear(96, hidden), nn.LayerNorm(hidden)
        )
        self.residual = nn.Linear(hidden, 1)
        self.context = nn.Sequential(
            nn.Linear(hidden * 2, 48), nn.SiLU(), nn.Linear(48, hidden + 1)
        )
        self.step = nn.Embedding(2, hidden)
        self.transition = nn.Sequential(
            nn.Linear(hidden * 2, 64), nn.SiLU(), nn.Linear(64, hidden)
        )
        nn.init.zeros_(self.residual.weight)
        nn.init.zeros_(self.residual.bias)
        nn.init.zeros_(self.context[-1].weight)
        nn.init.zeros_(self.context[-1].bias)

    def joint(self, z, guide):
        if z.ndim != 3 or z.shape[1] != 2 or guide.shape != z.shape[:2]:
            raise ValueError("expected exactly two continuations")
        v = torch.logit(guide, eps=1e-5) + self.residual(z).squeeze(-1)
        a, b = z.unbind(1)
        delta = b - a
        mean = (a + b) * 0.5
        gate = self.context(torch.cat((mean, delta.abs()), dim=-1))
        # The shared term scores agreement. Only the directional term
        # changes sign when the continuations are exchanged.
        shared = (v[:, 0] + v[:, 1]) * 0.25
        disagreement = gate[:, 0] - 1.7
        direction = (v[:, 1] - v[:, 0]) * 0.5 + (delta * gate[:, 1:]).sum(
            -1
        ) / math.sqrt(z.size(-1))
        logits = torch.stack(
            (-shared, disagreement - direction, disagreement + direction, shared), 1
        )
        return logits, v

    def predict(self, z, horizon):
        # Predict each branch conditional on the shared context of both.
        # Interchanging the branches must negate their predicted difference.
        common = z.mean(1) + self.step(horizon)
        forecast = self.transition(
            torch.cat((z, common[:, None, :].expand_as(z)), dim=-1)
        )
        return forecast[:, 1] - forecast[:, 0]

    def target(self):
        return deepcopy(self.body).eval().requires_grad_(False)


def labels(y):
    """Fractional labels use the same tie-break draw on both lines."""
    a, b = y.unbind(1)
    return torch.stack(
        (1 - torch.maximum(a, b), (a - b).relu(), (b - a).relu(), torch.minimum(a, b)),
        1,
    )


def advantage(logits):
    p = logits.softmax(-1)
    return p[:, 2] - p[:, 1]


def objective(logits, v, y):
    likelihood = -(labels(y) * logits.log_softmax(-1)).sum(-1).mean()
    effect = F.mse_loss(advantage(logits), y[:, 1] - y[:, 0])
    return likelihood + 2 * effect + 0.25 * F.binary_cross_entropy_with_logits(v, y)


def prediction_loss(net, z, horizon, target):
    if target.requires_grad or target.shape != z.shape:
        raise ValueError("expected a detached pair of future embeddings")
    diff = target[:, 1] - target[:, 0]
    valid = diff.square().sum(-1) > 1e-5
    if not valid.any():
        return z.sum() * 0
    return (
        1
        - F.cosine_similarity(net.predict(z[valid], horizon[valid]), diff[valid]).mean()
    )
