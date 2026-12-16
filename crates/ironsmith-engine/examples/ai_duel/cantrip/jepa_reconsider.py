"""Ask the pair head only after two positive forecasts failed to change v115's move."""

import numpy as np
import torch

from jepa_card_player import visible
from jepa_features import digest
from jepa_pivotal_data import ARMS, check, read, windows
from jepa_pivotal_train import matched, parent
from jepa_scale import RUNS
from jepa_worlds import fingerprint

SUPPORT = 0.016
SOURCES = ("search", "warm_jepa", "warm_control", "jepa", "control")


def options(probe):
    """Keep positive changes on both draws, including those below the normal margin."""
    moves = probe["choices"]
    if probe["chosen"] != moves[0]:
        return []
    ok = [t for t in probe["trials"] if "values" in t]
    if len(ok) != 2:
        return []
    values = np.array([t["values"] for t in ok], float)
    check(
        len(set(moves)) == len(moves)
        and values.shape == (2, len(moves))
        and np.isfinite(values).all()
        and values.min() >= 0
        and values.max() <= 1
        and ok[0]["salt"] != ok[1]["salt"],
        "bad draw pair",
    )
    result = []
    for j, move in enumerate(moves[1:], 1):
        gaps = values[:, j] - values[:, 0]
        if gaps.min() > 0 and gaps.max() > SUPPORT:
            result.append(dict(move=move, gaps=gaps.tolist()))
    return sorted(result, key=lambda r: -sum(r["gaps"]))


def decide(candidates, scores=None):
    """Select by average simulated improvement or by positive model advantage."""
    if scores is None:
        return candidates[0]["move"] if candidates else None
    check(
        len(candidates) == len(scores) and np.isfinite(scores).all(),
        "missing or nonfinite predictions",
    )
    if not candidates or max(scores) <= 0:
        return None
    return candidates[int(np.argmax(scores))]["move"]


def load_models(a, final):
    folder = a / "pivotal"
    cfg = read(folder / "settings.json")
    models = {}
    hashes = {}
    if final:
        complete = read(folder / "complete/settings.json")
        check(
            complete["plan"] == digest(folder / "settings.json"),
            "different training plan",
        )
        matched({k: complete["arms"][k]["history"] for k in ARMS})
    for k in ARMS:
        h = digest(a / RUNS[k] / "model.pt")
        check(h == cfg["warm"][k], "different parent")
        net = parent(a, k)
        name = "warm_" + k
        if final:
            name = k
            path = folder / k / "model.pt"
            h = digest(path)
            arm = complete["arms"][k]
            check(
                h == arm["model"] and len(arm["history"]) == len(windows()),
                "incomplete training",
            )
            state = torch.load(path, map_location="cpu", weights_only=True)
            check(
                state["plan"] == complete["plan"]
                and state["arm"] == k
                and state["history"] == arm["history"],
                "mismatched checkpoint",
            )
            net.load_state_dict(state["net"])
        models[name] = net.eval().requires_grad_(False)
        hashes[name] = h
    check(len(set(hashes.values())) == 2, "duplicated model")
    return models, hashes


@torch.inference_mode()
def predict(net, row, candidates, warm=False):
    check(
        set(row) == {"x", "actor", "turn", "ask", "base"} and row["actor"] in (0, 1),
        "only the acting seat's root",
    )
    raw = bytes.fromhex(row["x"])
    moves = [r["move"] for r in candidates]
    base = row["base"]
    check(
        len(moves) > 0
        and len({base, *moves}) == len(moves) + 1
        and raw[0] == 4
        and not raw[5]
        and all(0 <= i < raw[4] for i in [base, *moves]),
        "invalid candidate",
    )
    n = len(moves)
    x = tuple(
        v.expand(n, *v.shape[1:]).contiguous() for v in visible([raw], row["actor"])
    )
    pair = torch.tensor([[m, base] for m in moves]) + raw[3]
    check(x[-1][torch.arange(n)[:, None], pair].all(), "unsupported action")
    dist, direct = net.predict(x, pair)
    # The pair head is randomly initialized on the archived warm checkpoints.
    # Only the two original action probabilities are used on those models.
    if warm:
        return dict(scores=direct.tolist())
    check(
        torch.isfinite(dist).all()
        and dist.min() >= 0
        and torch.allclose(dist.sum(1), torch.ones(n)),
        "invalid distribution",
    )
    return dict(
        scores=(dist[:, 2] - dist[:, 0]).tolist(),
        distribution=dist.tolist(),
        direct=direct.tolist(),
    )


def observe(row):
    check(
        not set(row).intersection(
            {
                "truth",
                "seed",
                "winner",
                "end",
                "label",
                "sampled_opponent",
                "outcome",
                "pair",
            }
        )
        and row.get("node", 0) == 0,
        "privileged input",
    )
    return {k: row[k] for k in ("x", "actor", "turn", "ask", "base")}


class Reconsider:
    """Keep every accepted resource action, including the protected follow-through."""

    def __init__(self, main, model=None, warm=False):
        self.main, self.model, self.warm = main, model, warm
        self.probes, self.cost = main.probes, main.cost
        self.votes = []

    def done(self):
        return self.main.done()

    def decide(self, h, row, prev, index):
        public = observe(row)
        check(public["actor"] == self.main.seat, "wrong seat")
        before = len(self.probes)
        move = self.main.decide(h, row, prev, index)
        if move != row["base"] or len(self.probes) == before:
            return move
        p = self.probes[-1]
        check(
            p["index"] == index
            and p["observation"] == fingerprint(public)
            and p["choices"][0] == move,
            "probe mismatch",
        )
        candidates = options(p)
        if not candidates:
            return move
        record = (
            predict(self.model, public, candidates, self.warm)
            if self.model is not None
            else {}
        )
        pick = decide(candidates, record.get("scores"))
        answer = move if pick is None else pick
        self.votes.append(
            dict(index=index, candidates=candidates, chosen=answer, **record)
        )
        return answer
