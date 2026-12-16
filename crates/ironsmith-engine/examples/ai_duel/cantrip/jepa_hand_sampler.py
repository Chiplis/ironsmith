"""Learn per-copy sampling rates for exactly-sized, unordered opposing hands."""

from functools import lru_cache
import math
import numpy as np
import torch
from torch import nn

STEPS = 4
ORDER = 40


class Rates(nn.Module):
    """Share one cell across candidate cards, retaining the last four turns."""

    def __init__(self, width):
        super().__init__()
        self.cell = nn.GRUCell(width, 24)
        self.out = nn.Sequential(nn.Linear(24, 16), nn.SiLU(), nn.Linear(16, 1))

    def forward(self, x, links):
        # Index zero is padding. Missing past observations reset the cell.
        state = None
        for idx in links.unbind(1):
            state = self.cell(x[idx], state) * idx.ne(0).unsqueeze(1)
        return self.out(state).squeeze(1)


def align(meta, names):
    """Link each still possible card only to earlier views of that same player."""
    offsets = np.zeros((len(names) + 1, STEPS), dtype=np.int64)
    last = {}
    for job, fold, seed, seat, t, first, size, _ in meta:
        key = (job, fold, seed, seat)
        previous, by_name = last.get(key, (0, {}))
        if previous >= t:
            raise ValueError("out of order hand context")
        now = names[first : first + size]
        if previous + 1 == t and by_name:
            prior = [by_name.get(card, 0) for card in now]
            offsets[first + 1 : first + 1 + size, :-1] = offsets[prior, 1:]
        end = np.arange(first + 1, first + 1 + size)
        offsets[end, -1] = end
        last[key] = (t, dict(zip(now, end)))
    return offsets


def weight(logit, group, batch, legacy=False):
    n = torch.bincount(group, minlength=batch).clamp_min(1)
    mean = logit.new_zeros(batch).index_add_(0, group, logit) / n
    limit = 2.0 if legacy else 2.9
    return (
        ((logit - mean[group]) * (0.75 if legacy else 1.0)).clamp(-limit, limit).exp()
    )


@lru_cache(maxsize=1)
def rule():
    nodes, w = np.polynomial.laguerre.laggauss(ORDER)
    return torch.from_numpy(nodes), torch.from_numpy(np.log(w))


def log_specific(rates, remaining):
    """Log probability of a specified set of physical cards, without its permutations.

    Give each copy an independent exponential clock at its predicted rate. The
    smallest unchosen clock has rate R. Integrate the chance that every chosen
    clock rang before it, substituting u = time * R. Zero slots are padding.
    """
    nodes, logw = rule()
    valid = rates > 0
    z = rates.double().masked_fill(~valid, 1.0) / remaining.double()[:, None]
    terms = torch.log(-torch.expm1(-z[:, :, None] * nodes))
    return torch.logsumexp(logw + (terms * valid[:, :, None]).sum(1), dim=1)


def exact(rates, remaining):
    """Independent subset recurrence, summing every possible draw order."""
    w = np.asarray(rates, dtype=np.float64)
    r = np.asarray(remaining, dtype=np.float64)
    if (
        w.ndim != 2
        or (w < 0).any()
        or (r <= 0).any()
        or not np.isfinite(w).all()
        or not np.isfinite(r).all()
    ):
        raise ValueError("invalid rates")
    result = np.zeros(len(r))
    lengths = (w > 0).sum(1)
    for h in np.unique(lengths):
        take = np.where(lengths == h)[0]
        part = w[take]
        if np.any(part[:, :h] == 0):
            raise ValueError("non-trailing padding")
        odds = part[:, :h]
        left = r[take]
        # F(S) is the probability we draw S before any unchosen card,
        # given that only the cards in S and the unchosen cards remain.
        dp = np.ones((1 << int(h), len(take)))
        for mask in range(1, len(dp)):
            prob = np.zeros(len(take))
            total = left.copy()
            for j in range(h):
                if mask & (1 << j):
                    total += odds[:, j]
                    prob += odds[:, j] * dp[mask ^ (1 << j)]
            dp[mask] = prob / total
        result[take] = dp[-1]
    return result


def multiplicity(copies, n):
    """Number of physical sets giving the same observed multiset of names."""
    return sum(
        math.log(math.comb(int(m), int(y))) for m, y in zip(copies, n, strict=True) if y
    )
