"""Two conditional hand distributions with either a shared latent draw or pooled rates."""

from copy import deepcopy

import numpy as np
import torch
from torch import nn
from torch.nn import functional as F
from jepa_hand_sampler import weight, log_specific, exact


def pool(rates, logp, copies, group):
    """Match the mixture's first draw for every physical copy, then fix those rates."""
    n = len(logp)
    mass = rates.new_zeros((n, 2)).index_add_(0, group, rates * copies[:, None])
    per_copy = (rates * (logp.exp() / mass)[group]).sum(1)
    # Group-wise scaling leaves every draw probability invariant. Recenter
    # so that even the pooled rates fit inside the native [0.05, 20] limits.
    zeros = rates.new_zeros(n)
    lo = zeros.scatter_reduce(0, group, per_copy, "amin", include_self=False)
    hi = zeros.scatter_reduce(0, group, per_copy, "amax", include_self=False)
    return per_copy / (lo * hi).sqrt().detach()[group]


class Hands(nn.Module):
    def __init__(self, teacher):
        super().__init__()
        self.cell = deepcopy(teacher.cell).requires_grad_(True)
        self.base = deepcopy(teacher.out).requires_grad_(True)
        self.offset = nn.Sequential(nn.Linear(24, 16), nn.SiLU(), nn.Linear(16, 1))
        self.gate = nn.Linear(24, 1, bias=True)
        # Small asymmetry avoids a stationary solution at the warm start.
        with torch.no_grad():
            self.offset[-1].weight.mul_(0.5)
            self.offset[-1].bias.zero_()

    def forward(self, x, links, copies, group, n):
        state = None
        for idx in links.unbind(1):
            state = self.cell(x[idx], state) * idx.ne(0).unsqueeze(1)
        base = self.base(state).flatten()
        delta = self.offset(state).flatten()
        rates = torch.stack(
            [weight(base + shift, group, n) for shift in (delta, -delta)], 1
        )
        total = copies.new_zeros(n).index_add_(0, group, copies)
        summary = state.new_zeros(n, 24).index_add_(
            0, group, state * (copies / total[group])[:, None]
        )
        gate = self.gate(summary)
        return rates, F.log_softmax(torch.cat((gate, torch.zeros_like(gate)), 1), 1)


def distribution(rates, logp, copies, group, arm):
    if arm == "mixture":
        return rates, logp
    if arm == "pooled":
        return pool(rates, logp, copies, group)[:, None], torch.zeros_like(logp[:, :1])
    raise ValueError(arm)


def likelihood(w, logp, group, slots, other, reference=False):
    """Log probability of one physical subset. Multiplicity is parameter independent."""
    chosen = F.pad(w, (0, 0, 1, 0))[slots]
    remaining = logp.new_zeros(logp.shape).index_add_(0, group, w * other[:, None])
    parts = []
    for selected, left in zip(chosen.unbind(2), remaining.unbind(1), strict=True):
        if reference:
            parts.append(
                torch.from_numpy(np.log(exact(selected.numpy(), left.numpy())))
            )
        else:
            parts.append(log_specific(selected, left))
    return torch.logsumexp(torch.stack(parts, 1) + logp.double(), dim=1)
