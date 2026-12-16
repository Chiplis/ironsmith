"""Use the frozen card transformer inside v115's existing sampled search."""

from pathlib import Path
import numpy as np
import torch

from jepa_features import unpack
from jepa_race import assets
from jepa_transformer import CardJEPA, model
from network import PIN


def model_path(root, name):
    if not name or name in (".", "..") or Path(name).name != name:
        raise ValueError("expected the name of a training run")
    return root / name / "model.pt"


def visible(raw, seat):
    decoded = unpack(raw)
    if (decoded["nums"][:, 1:3, 18].argmax(1) != seat).any():
        raise ValueError("incorrect transformer perspective")
    return tuple(torch.from_numpy(decoded[k]) for k in model.INPUTS)


class CardPlayer:
    def __init__(self, base, path):
        state = torch.load(path, map_location="cpu", weights_only=True)
        cfg = state["config"]
        if (
            cfg["schema"] != 1
            or cfg["assets"] != assets()
            or cfg["pin"] != PIN
            or cfg["smoke"]
            or not state["history"]
            or not cfg["shards"]
        ):
            raise ValueError("invalid card model")
        table = np.zeros_like(state["net"]["encoder.net.table"].numpy())
        self.net = CardJEPA(cfg["size"], table, cfg["seed"])
        self.net.load_state_dict(state["net"])
        self.net.eval()
        self.base = base

    @torch.inference_mode()
    def values(self, states, seat):
        # Actual terminals retain the score used by the ordinary planner.
        initial = self.base.values(states, seat)
        ids = [i for i, row in enumerate(states) if "winner" not in row]
        if ids:
            x = visible([bytes.fromhex(states[i]["x"]) for i in ids], seat)
            z = self.net.encoder(x)[1]
            pred = self.net.value(z).flatten().sigmoid().numpy()
            if not np.isfinite(pred).all():
                raise ValueError("nonfinite card value")
            initial[ids] = 0.65 * initial[ids] + 0.35 * pred
        return initial

    @torch.inference_mode()
    def actions(self, row, choices):
        if "truth" in row or row.get("node", 0) != 0 or row["base"] != choices[0]:
            raise ValueError("expected a visible root")
        raw = bytes.fromhex(row["x"])
        if not all(0 <= j < raw[4] for j in choices):
            raise ValueError("illegal action")
        x = visible([raw], row["actor"])
        tokens, z = self.net.encoder(x)
        ids = torch.tensor(choices)[None] + raw[3]
        actions = self.net.select(tokens, ids)
        q = []
        for h in (0, 1):
            _, score = self.net.forecast(
                z[:, None, :].expand_as(actions), actions, torch.tensor([[h]])
            )
            q.append(score.sigmoid())
        values = torch.stack(q).mean(0)[0]
        if not torch.isfinite(values).all():
            raise ValueError("nonfinite action value")
        return values.tolist()


def adjust(scores, states, q, indices=None):
    """Use the root prediction as weak evidence only for observed differences.

    Keep the sign of every sampled comparison. No action score can turn a
    tie into a gain, change a terminal result or supply another sample.
    """
    if len(scores) != len(states) or "winner" in states[0]:
        return scores
    prior = np.asarray(q)
    if indices is not None:
        prior = prior[indices]
    if (
        scores.shape != prior.shape
        or not np.isfinite(prior).all()
        or (prior < 0).any()
        or (prior > 1).any()
    ):
        raise ValueError("invalid action scores")
    cap = np.minimum(0.016, np.abs(scores - scores[0]) * 0.4)
    bonus = np.clip(0.22 * (prior - prior[0]), -cap, cap)
    for i, state in enumerate(states):
        if "winner" in state:
            bonus[i] = 0
    return np.clip(scores + bonus, 0, 1)
