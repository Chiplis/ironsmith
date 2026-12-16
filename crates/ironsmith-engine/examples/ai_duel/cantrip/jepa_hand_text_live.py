"""Public-view inference with a frozen hand GRU and card-dependent rate correction."""

import torch
from jepa_frontier import check
from jepa_hand_context import observed
from jepa_hand_player import Prior, tensor
from jepa_hand_sampler import weight


class Corrected(Prior):
    def __init__(self, net, lookup):
        super().__init__(net)
        check(
            tuple(lookup.shape) == (len(self.names), 25)
            and torch.isfinite(lookup).all(),
            "invalid correction",
        )
        self.lookup = lookup.detach()

    @torch.inference_mode()
    def predict(self, memory, row):
        # The base player owns the completeness checks and the fallback behavior.
        result = super().predict(memory, row)
        if result["mode"] != "model":
            return result
        views = observed([bytes.fromhex(x) for _, x in memory.views(row)])
        ids = views[-1]["names"]
        x, links = tensor(views)
        state = None
        for step in links.T:
            state = self.net.cell(x[step], state) * step.ne(0)[:, None]
        shifts = self.lookup[torch.tensor(ids, dtype=torch.long)]
        z = (
            self.net.out(state).flatten()
            + shifts[:, 0]
            + (state * shifts[:, 1:]).sum(1) / (24**0.5)
        )
        rates = weight(z, torch.zeros(len(state), dtype=torch.long), 1)
        check(
            torch.isfinite(rates).all() and rates.min() > 0.05 and rates.max() < 20,
            "native rate range",
        )
        result["weights"] = {
            self.names[int(card)]: w.item() for card, w in zip(ids, rates, strict=True)
        }
        return result
