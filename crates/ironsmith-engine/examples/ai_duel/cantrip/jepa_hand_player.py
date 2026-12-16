"""Turn a single seat's recent observations into a prior for native simulations."""

from collections import deque
from hashlib import sha256
import json
from pathlib import Path
import numpy as np
import torch
from jepa_distance import public
from jepa_frontier import check
from jepa_hand_context import observed
from jepa_hand_sampler import weight, STEPS


class Memory:
    def __init__(self, seat):
        self.seat = seat
        self.frames = deque(maxlen=STEPS)

    def observe(self, row):
        public(row)
        t = row["turn"]
        check(
            row["actor"] == self.seat and (not self.frames or self.frames[-1][0] <= t),
            "wrong view",
        )
        if not self.frames or t != self.frames[-1][0]:
            self.frames.append((t, row["x"]))

    def views(self, row):
        self.observe(row)
        # Replace this turn's first prompt with the current one for the
        # prediction. Keep the first prompt for forecasts made on later turns.
        window = [(row["turn"], row["x"])]
        for t, x in reversed(list(self.frames)[:-1]):
            if window[-1][0] != t + 1:
                break
            window.append((t, x))
        return window[::-1]


def tensor(views):
    """Rebuild each sequence by card name, never by its position in a hand."""
    current = views[-1]
    batch = len(current["names"])
    x = np.zeros((1 + batch * STEPS, current["x"].shape[1]), dtype=np.float16)
    slots = np.zeros((batch, STEPS), dtype=np.int64)
    for i, name in enumerate(current["names"]):
        for step, view in enumerate(reversed(views)):
            if step >= STEPS or not view["complete"]:
                break
            where = np.flatnonzero(view["names"] == name)
            if len(where) != 1:
                break
            p = 1 + i * STEPS + step
            slots[i, STEPS - step - 1] = p
            x[p] = view["x"][where[0]]
    return torch.from_numpy(x.astype("f")), torch.from_numpy(slots)


class Prior:
    def __init__(self, net):
        self.net = net.eval()
        self.names = [""] + json.loads(Path("names.json").read_text())

    @torch.inference_mode()
    def predict(self, memory, row):
        frames = memory.views(row)
        raw = [bytes.fromhex(x) for _, x in frames]
        evidence = dict(frames=[sha256(r).hexdigest() for r in raw], weights={})
        context = observed(raw)
        for (turn, _), view in zip(frames, context, strict=True):
            check(
                view["turn"] == turn and view["seat"] == memory.seat,
                "observation mismatch",
            )
        now = context[-1]
        if not now["complete"] or not len(now["names"]):
            return dict(evidence, mode="incomplete")
        if now["unknown"] <= 0:
            return dict(evidence, mode="known")
        if now["unknown"] > 9 or now["copies"].sum() <= now["unknown"]:
            return dict(evidence, mode="size")
        logits = self.net(*tensor(context))
        rates = weight(logits, torch.zeros_like(logits, dtype=torch.long), 1)
        check(
            torch.isfinite(rates).all() and rates.min() > 0.05 and rates.max() < 20,
            "bad rates",
        )
        weights = {
            self.names[name]: float(w)
            for name, w in zip(now["names"], rates, strict=True)
        }
        return dict(evidence, mode="model", weights=weights)


class WeightedHost:
    """Attach the same per-copy rates to every new simulated world, never a live move."""

    def __init__(self, host, weights):
        self.host, self.weights = host, weights

    def ask(self, cmd, *args):
        if cmd in ("path_begin", "paths"):
            check(len(args) == 4 and args[-1] == {}, "conflicting prior")
            return self.host.ask(cmd, *args[:-1], self.weights)
        check(
            cmd in ("path_until", "path_finish", "path_drop", "path_discard"),
            "not a simulation",
        )
        return self.host.ask(cmd, *args)
