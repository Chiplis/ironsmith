"""Action-pair outcome model on top of the 5.26M Cantrip predictor."""

import torch
from torch import nn
from torch.nn import functional as F

from jepa_transformer import CardJEPA, SIZES, objective


class OutcomePair(nn.Module):
    """Model the probability of a change separately from who benefits.

    The change probability is invariant to action order. The two conditional
    scores share weights. Exchanging actions negates the signed advantage.
    """

    def __init__(self, width, rank=48):
        super().__init__()
        self.move = nn.Sequential(nn.Linear(2 * width, rank), nn.LayerNorm(rank))
        self.public = nn.Linear(width, rank)
        self.context = nn.Sequential(
            nn.Linear(3 * rank, 2 * rank),
            nn.SiLU(),
            nn.Linear(2 * rank, rank),
            nn.SiLU(),
        )
        self.change = nn.Linear(rank, 1)
        self.direction = nn.Sequential(
            nn.Linear(2 * rank, rank), nn.SiLU(), nn.Linear(rank, 1, bias=False)
        )
        nn.init.constant_(self.change.bias, -2.4)

    def forward(self, z, moves, futures):
        if (
            moves.shape != futures.shape
            or moves.ndim != 3
            or moves.shape[1] != 2
            or z.shape != moves[:, 0].shape
        ):
            raise ValueError("expected a pair of actions for each position")
        v = self.move(torch.cat([moves, futures], -1))
        a, b = v.unbind(1)
        shared = self.context(
            torch.cat((self.public(z), (a + b) * 0.5, (a - b).abs()), -1)
        )
        difference = (a - b) * 0.5
        score = self.direction(
            torch.cat(
                (
                    torch.stack([difference, -difference], 1),
                    shared[:, None, :].expand_as(v),
                ),
                -1,
            )
        ).squeeze(-1)
        return (
            self.change(shared).flatten().float(),
            (score[:, 0] - score[:, 1]).float(),
        )


def probabilities(change, direction):
    """Return probabilities for harm, no change and rescue in this order."""
    p = change.sigmoid()
    return torch.stack((p * (-direction).sigmoid(), 1 - p, p * direction.sigmoid()), -1)


class Pivotal(CardJEPA):
    def __init__(self, size, table, seed):
        super().__init__(size, table, seed)
        self.pair = OutcomePair(SIZES[size][0])

    def forward(self, inputs, index, horizon):
        tokens, z = self.encoder(inputs)
        act = self.select(tokens, index)
        future, q = self.forecast(z[:, None, :].expand_as(act), act, horizon[:, None])
        change, direction = self.pair(z, act, future)
        policy = self.policy(tokens).squeeze(-1).float().masked_fill(~inputs[-1], -1e9)
        return dict(
            z=z.float(),
            value=self.value(z).squeeze(-1).float(),
            policy=policy,
            future=future.float(),
            q=q.float(),
            finish=self.finish(future).squeeze(-1).float(),
            change=change,
            direction=direction,
        )

    @torch.no_grad()
    def predict(self, inputs, index):
        tokens, z = self.encoder(inputs)
        act = self.select(tokens, index)
        distribution = []
        raw = []
        for horizon in [0, 1]:
            future, q = self.forecast(
                z[:, None, :].expand_as(act),
                act,
                index[:, :1].new_full((len(index), 1), horizon),
            )
            distribution.append(probabilities(*self.pair(z, act, future)))
            raw.append(q.sigmoid())
        dist = torch.stack(distribution).mean(0)
        p = torch.stack(raw).mean(0)
        same = index[:, 0] == index[:, 1]
        identity = dist.new_tensor([0.0, 1.0, 0.0]).expand_as(dist)
        return torch.where(same[:, None], identity, dist), p[:, 0] - p[:, 1]


def losses(out, data):
    action = data["action"]
    paired = (action[:, 0] != action[:, 1]).float()
    delta = data["win"][:, 0] - data["win"][:, 1]
    # A draw vs an outright win counts as half a change. The archived
    # minibatch sampler repeats ties 6 times and other pairs 12 times.
    weight = paired / (1 + (delta != 0).float())
    amount = delta.abs()
    hit = F.binary_cross_entropy_with_logits(out["change"], amount, reduction="none")
    side = F.softplus(-out["direction"] * delta.sign())
    return (weight * hit).sum() / weight.sum().clamp_min(0.5), (
        weight * amount * side
    ).sum() / (weight * amount).sum().clamp_min(0.25)


def joint_loss(out, data, target, scale):
    hit, side = losses(out, data)
    return objective(out, data, target, scale) + 0.35 * hit + 0.25 * side
