"""Distill engine counterfactuals. Hold out entire positions, including their subtrees."""

from pathlib import Path
import argparse
import json
from collections import defaultdict
import torch
from torch import nn
import numpy as np
import train_seven

BASIC = ("prowess", "stacking", "timing")
EVENTS = BASIC + ("noncreature", "spells", "second")
ALL = EVENTS + ("trample", "double")


def samples(files):
    seen = set()
    out = []
    for path in files:
        for line in path.read_text().splitlines():
            r = json.loads(line)
            if r["seed"] in seen or r["family"] not in ALL:
                raise ValueError("duplicate or unknown lesson")
            seen.add(r["seed"])
            for m in r["menus"]:
                if (
                    len(m["x"]) != len(m["q"])
                    or not 2 <= len(m["x"]) <= 12
                    or any(len(v) != 32 for v in m["x"])
                    or not 0 <= m["pick"] < len(m["q"])
                    or not 0 <= m["depth"] < 3
                    or not np.isfinite(m["x"]).all()
                    or not np.isfinite(m["q"]).all()
                ):
                    raise ValueError("bad lesson")
                if max(m["q"]) != min(m["q"]):
                    out.append((r["seed"], r["family"], m))
    return out


def pack(rows):
    x = torch.zeros(len(rows), max(len(m["x"]) for _, _, m in rows), 32)
    q = torch.full(x.shape[:2], -torch.inf)
    for i, (_, _, m) in enumerate(rows):
        n = len(m["q"])
        x[i, :n] = torch.tensor(m["x"])
        q[i, :n] = torch.tensor(m["q"])
    return x, q


class Specialist(nn.Module):
    def __init__(self):
        super().__init__()
        self.hidden = nn.Sequential(nn.Linear(32, 32), nn.ReLU())
        self.policy = nn.Linear(32, 1, bias=False)
        self.aux = nn.Linear(32, 2)

    def forward(self, x):
        h = self.hidden(x)
        return self.policy(h).squeeze(-1), self.aux(h)


def objective(model, x, q):
    logits, aux = model(x)
    valid = torch.isfinite(q)
    best = q.amax(1, keepdim=True)
    good = q == best
    # Put mass on any optimal choice. Splitting equally over tied moves
    # confuses a plurality of acceptable moves with strong preferences.
    z = logits.masked_fill(~valid, -torch.inf)
    policy = z.logsumexp(1) - z.masked_fill(~good, -torch.inf).logsumexp(1)
    regret = ((best - q) / 12).clamp(0, 1)
    side = (
        aux[:, :, 0] - regret
    ).square() + nn.functional.binary_cross_entropy_with_logits(
        aux[:, :, 1], (q == 100).float(), reduction="none"
    )
    return policy + 0.2 * (side * valid).sum(1) / valid.sum(1)


def train(rows, stage, weights):
    torch.manual_seed(116)
    model = Specialist()
    x, q = pack(rows)
    weight = torch.tensor([weights.get(f, 1.0) for _, f, _ in rows], dtype=torch.float)
    weight /= weight.mean()
    opt = torch.optim.AdamW(model.parameters(), lr=0.008)
    for _ in range(32):
        for i in torch.randperm(len(rows)).split(256):
            loss = (objective(model, x[i], q[i]) * weight[i]).mean()
            opt.zero_grad()
            loss.backward()
            opt.step()
    with torch.no_grad():
        checks = x[:12].reshape(-1, 32)
        layer = model.hidden[0]
        head = dict(
            schema="ironsmith-cast-order-v1",
            stage=stage,
            margin=0.45,
            input=layer.weight.tolist(),
            bias=layer.bias.tolist(),
            output=model.policy.weight[0].tolist(),
            checks=list(zip(checks.tolist(), model(checks)[0].tolist())),
        )
    return model, head


@torch.no_grad()
def diagnose(model, rows, margin):
    x, q = pack(rows)
    z = model(x)[0].masked_fill(~q.isfinite(), -torch.inf)
    pick = torch.tensor([m["pick"] for _, _, m in rows])
    z[torch.arange(len(rows)), pick] += margin
    gap = (q.amax(1) - q[torch.arange(len(rows)), z.argmax(1)]).tolist()
    by = defaultdict(list)
    for (_, f, _), v in zip(rows, gap, strict=True):
        by[f].append(v)
    return {
        f: dict(n=len(v), misses=sum(x > 0 for x in v), mean_regret=sum(v) / len(v))
        for f, v in by.items()
    }


def human(root):
    # FDN fitting, BLB threshold, DSK reporting only. No Arena id is a feature.
    h, _ = train_seven.train(root)
    x, (_, y), _ = train_seven.load(root, "DSK")
    prob = 1 / (1 + np.exp(-(x @ np.array(h["weights"]))))
    return h, dict(
        train=len(train_seven.load(root, "FDN")[0]),
        held_out=len(y),
        agreement=float(np.mean((prob >= h["threshold"]) == y)),
        always_keep=float(np.mean(y)),
    )


def fit(base, files, hands, out, reviews=()):
    torch.set_num_threads(1)
    data = samples(files)
    extra = samples(reviews)
    if {r[0] for r in extra} & {r[0] for r in data}:
        raise ValueError("review overlaps a training or calibration position")
    # Every eighth group of eight seeds is for adaptive weighting only.
    train_rows = [r for r in data if (r[0] // 8) % 8 != 0]
    dev = [r for r in data if (r[0] // 8) % 8 == 0]
    if set(f for _, f, _ in dev) != set(ALL):
        raise ValueError("missing calibration families")
    results = {}
    weights = {}
    for stage in range(116, 121):
        rows = [
            r
            for r in train_rows
            if r[1] in (BASIC if stage <= 117 else EVENTS if stage == 118 else ALL)
            and (
                stage != 116
                or (r[2]["depth"] == 0 and len(r[2]["q"]) >= 3 and r[2]["x"][0][0] == 0)
            )
        ]
        if stage == 120:
            rows.extend(extra)
        model, head = train(rows, stage, weights)
        report = dict(
            train=len(rows),
            weights=weights,
            calibration=diagnose(model, dev, head["margin"]),
        )
        if stage == 119:
            weights = {
                f: 1 + 3 * v["misses"] / v["n"] + min(1, v["mean_regret"] / 5)
                for f, v in report["calibration"].items()
            }
        if stage == 120:
            head["human"], report["human"] = human(hands)
            report["review_menus"] = len(extra)
        results[stage] = report
        checkpoint = json.loads(base.read_bytes())
        if (
            "academy" in checkpoint
            or checkpoint["planner"].get("direct") != "agreement-v1"
        ):
            raise ValueError("expected v115")
        checkpoint["academy"] = head
        (out / f"v{stage}.json").write_text(
            json.dumps(checkpoint, separators=(",", ":"), allow_nan=False)
        )
        print(stage, len(rows), flush=True)
    (out / "fit.json").write_text(json.dumps(results, indent=2, allow_nan=False))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    for key in ["base", "hands", "out"]:
        parser.add_argument(key, type=Path)
    parser.add_argument("lessons", type=Path, nargs="+")
    parser.add_argument("--review", action="append", default=[], type=Path)
    a = parser.parse_args()
    fit(a.base, a.lessons, a.hands, a.out, a.review)
