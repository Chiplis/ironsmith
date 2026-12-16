"""Action-conditioned Cantrip JEPA and paired v115 outcome supervision."""

import copy
import torch
from torch import nn
from torch.nn import functional as F
from network import model, restore

# Width, heads and blocks. Count trainable weights, excluding the text
# buffer and the moving average used only to construct training targets.
SIZES = {
    "small": (128, 4, 4),
    "medium": (240, 6, 6),
    "large": (384, 8, 10),
    "xl": (544, 8, 12),
}


def text_table():
    # Only the immutable public card-text buffer. No trained weights, deck
    # labels, intervention records or validation estimates are inherited.
    return restore("v125-64.pt").table.detach().numpy().copy()


class Encoder(nn.Module):
    def __init__(self, size, table, seed):
        super().__init__()
        w, h, d = SIZES[size]
        config = model.Config(width=w, heads=h, layers=d, ffn=4 * w, nums_log=True)
        self.net = model.build(config, table, seed=seed)
        # The upstream body retains all card, numerical, pointer and set
        # features. Replace its independent heads with a shared bottleneck.
        for name in ("value", "aux", "belief", "policy"):
            delattr(self.net, name)
        self.pool = nn.Sequential(nn.Linear(2 * w, w), nn.LayerNorm(w))

    def forward(self, inputs):
        kind, card, cats, ptrs, nums, legal = inputs
        tokens, summary = self.net.body(kind, card, cats, ptrs, nums)
        return tokens, self.pool(summary)


class CardJEPA(nn.Module):
    def __init__(self, size, table, seed):
        super().__init__()
        self.size = size
        w = SIZES[size][0]
        self.encoder = Encoder(size, table, seed)
        self.horizon = nn.Embedding(2, w)
        self.boundary = nn.Parameter(torch.zeros(w))
        self.dynamics = nn.Sequential(
            nn.Linear(2 * w, 2 * w), nn.GELU(), nn.Linear(2 * w, w), nn.LayerNorm(w)
        )
        self.value = nn.Sequential(nn.Linear(w, w), nn.GELU(), nn.Linear(w, 1))
        self.q = nn.Sequential(nn.Linear(3 * w, w), nn.GELU(), nn.Linear(w, 1))
        self.policy = nn.Sequential(nn.Linear(w, w), nn.GELU(), nn.Linear(w, 1))
        self.finish = nn.Linear(w, 1)

    def forecast(self, z, action, horizon):
        future = self.dynamics(torch.cat([z + self.horizon(horizon), action], dim=-1))
        q = self.q(torch.cat([z, action, future], dim=-1)).squeeze(-1)
        return future, q

    def select(self, tokens, index):
        w = tokens.shape[-1]
        a = tokens.gather(1, index.clamp_min(0)[:, :, None].expand(-1, -1, w))
        return torch.where(index[:, :, None] >= 0, a, self.boundary)

    def forward(self, inputs, index, horizon):
        tokens, z = self.encoder(inputs)
        act = self.select(tokens, index)
        future, q = self.forecast(z[:, None, :].expand_as(act), act, horizon[:, None])
        policy = self.policy(tokens).squeeze(-1).float().masked_fill(~inputs[-1], -1e9)
        value = self.value(z).squeeze(-1)
        return dict(
            z=z.float(),
            value=value.float(),
            policy=policy,
            future=future.float(),
            q=q.float(),
            finish=self.finish(future).squeeze(-1).float(),
        )

    def target(self):
        return copy.deepcopy(self.encoder).eval().requires_grad_(False)


@torch.no_grad()
def ema(encoder, target, rate=0.996):
    for a, b in zip(target.parameters(), encoder.parameters(), strict=True):
        a.lerp_(b, 1 - rate)


def mean_masked(x, mask):
    return (x * mask.float()).sum() / mask.float().sum().clamp_min(1)


def objective(out, batch, target, weight=1.0):
    """The first column is the actual action, the second the v115 action.
    The second column is used only for paired roots. A completed branch
    with no later position supplies an outcome, never a fabricated latent.
    """
    action, win, present = batch["action"], batch["win"], batch["present"]
    paired = action[:, 0] != action[:, 1]
    active = torch.stack([torch.ones_like(paired), paired], 1)
    value = F.binary_cross_entropy_with_logits(out["value"], win[:, 1])
    q = mean_masked(
        F.binary_cross_entropy_with_logits(out["q"], win, reduction="none"), active
    )
    done = mean_masked(
        F.binary_cross_entropy_with_logits(
            out["finish"], (~present).float(), reduction="none"
        ),
        active,
    )
    policy = mean_masked(
        F.cross_entropy(out["policy"], action[:, 1].clamp_min(0), reduction="none"),
        action[:, 1] >= 0,
    )
    # Matched regret. Swapping the actions negates the logit. Include ties
    # when fitting the actual probability difference, not as direction labels.
    change = win[:, 0] - win[:, 1]
    shift = out["q"][:, 0] - out["q"][:, 1]
    delta = out["q"].sigmoid()[:, 0] - out["q"].sigmoid()[:, 1]
    effect = mean_masked((delta - change).square(), paired)
    rank = mean_masked(F.softplus(-shift * change), paired & (change != 0))
    loss = value + 0.65 * q + 0.2 * done + 0.15 * policy + 0.55 * effect + 0.4 * rank
    if weight:
        if target is None or target.requires_grad:
            raise ValueError("expected stop-gradient future representations")
        valid = active & present
        prediction = out["future"]
        # Center the targets to remove shared card-pool and game features.
        # Predict how the difference itself evolves on a matched shuffle.
        center = (target * valid[:, :, None]).sum(
            (0, 1)
        ) / valid.sum().float().clamp_min(1)
        match = mean_masked(
            1 - F.cosine_similarity(prediction, target - center, dim=-1), valid
        )
        diff = target[:, 0] - target[:, 1]
        pred = prediction[:, 0] - prediction[:, 1]
        contrast = mean_masked(
            1 - F.cosine_similarity(pred, diff, dim=-1),
            valid[:, 0] & valid[:, 1] & (diff.square().sum(-1) > 1e-5),
        )
        spread = F.relu(
            0.45 - torch.sqrt(out["z"].var(0, unbiased=False) + 1e-4)
        ).mean()
        loss = loss + weight * (0.45 * match + 0.2 * contrast + 0.25 * spread)
    return loss
