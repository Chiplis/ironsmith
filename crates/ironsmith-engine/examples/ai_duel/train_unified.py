"""Distill one strategic policy with terminal, finite-horizon and threat supervision."""

from pathlib import Path
import argparse, json
from collections import Counter
import torch
from torch import nn
import torch.nn.functional as F


class Evaluator(nn.Module):
    def __init__(self):
        super().__init__()
        self.first = nn.Linear(48, 64)
        self.second = nn.Linear(64, 32)
        self.output = nn.Linear(32, 5)

    def forward(self, x):
        return self.output(self.second(self.first(x).relu()).relu())

    def predict(self, x):
        z = self(x)
        return torch.stack(
            [
                z[..., 0],
                z[..., 1].sigmoid(),
                z[..., 2].tanh(),
                z[..., 3].sigmoid(),
                z[..., 4].sigmoid(),
            ],
            dim=-1,
        )


def feature(v, k):
    return (
        len(v) == 48
        and v[:3] == [int(i == k) for i in range(3)]
        and all(-8 <= t <= 8 for t in v)
    )


def read(files):
    seen = set()
    rows = []
    counts = Counter()
    for f in files:
        for line in f.read_text().splitlines():
            row = json.loads(line)
            seed, k = row["seed"], row["kind"]
            if seed in seen or k != seed % 3 or row["depth"] != 5 + (seed // 3) % 4:
                raise ValueError("invalid search split")
            seen.add(seed)
            counts["positions"] += 1
            if "labels" not in row:
                counts["no_menu"] += 1
                continue
            x, y = row["x"], row["labels"]
            if not (
                2 <= len(x) <= 8
                and len(x) == len(y)
                and 0 <= row["pick"] < len(x)
                and row["base"] == y[row["pick"]]
                and all(feature(v, k) for v in x)
            ):
                raise ValueError("invalid search menu")
            targets = []
            for v in y:
                if (
                    v["win"] not in (0, 0.5, 1)
                    or not -1 <= v["search"] <= 1
                    or len(v["threat"]) != 2
                    or not all(type(t) is bool for t in v["threat"])
                ):
                    raise ValueError("invalid outcome")
                counts["terminal_labels"] += 1
                counts["after_cutoff"] += int(not v["finished_in_window"])
                targets.append([v["win"], v["search"], *v["threat"]])
            counts["flips"] += int(len({z[0] for z in targets}) > 1)
            rows.append((seed, k, row["pick"], x, targets))
    return rows, dict(counts)


def real(files, used):
    x = []
    y = []
    seen = set(used)
    for file in files:
        for line in file.read_text().splitlines():
            g = json.loads(line)
            if (
                g["error"]
                or g["winner"] not in (0, 1)
                or g["seed"] in seen
                or g["seat"] != 2
            ):
                raise ValueError("invalid completed game")
            seen.add(g["seed"])
            for m in g["decisions"]:
                if not feature(m["x"], m["kind"]) or m["p"] not in (0, 1):
                    raise ValueError("invalid recorded menu")
                x.append(m["x"])
                y.append(float(g["winner"] == m["p"]))
    if not x:
        raise ValueError("no constructed outcomes")
    return torch.tensor(x, dtype=torch.float), torch.tensor(y), len(seen) - len(used)


def pack(rows):
    n = len(rows)
    x = torch.zeros(n, 8, 48)
    y = torch.zeros(n, 8, 4)
    mask = torch.zeros(n, 8, dtype=torch.bool)
    for i, (_, _, _, v, t) in enumerate(rows):
        j = len(v)
        x[i, :j] = torch.tensor(v)
        y[i, :j] = torch.tensor(t)
        mask[i, :j] = True
    return (
        x,
        y,
        mask,
        torch.tensor([r[2] for r in rows]),
        torch.tensor([r[1] for r in rows]),
    )


def objective(z, y, mask):
    # Prefer winning lines, then a better cutoff position if outcomes tie.
    win = F.binary_cross_entropy_with_logits(z[..., 1][mask], y[..., 0][mask])
    search = F.smooth_l1_loss(z[..., 2][mask].tanh(), y[..., 1][mask])
    forecast = F.binary_cross_entropy_with_logits(z[..., 3:][mask], y[..., 2:][mask])
    target = (y[..., 0] * 3 + y[..., 1] * 0.45).masked_fill(~mask, -torch.inf)
    best = target == target.amax(1, keepdim=True)
    logits = z[..., 0].masked_fill(~mask, -torch.inf)
    policy = (
        logits.logsumexp(1) - logits.masked_fill(~best, -torch.inf).logsumexp(1)
    ).mean()
    return policy + win + 0.6 * search + 0.4 * forecast


def score(z):
    return z[..., 0] + 2 * z[..., 1] + z[..., 2] - 0.35 * z[..., 3] - 0.15 * z[..., 4]


@torch.no_grad()
def assess(net, rows, margins=None, prior=None):
    x, y, mask, base, kinds = pack(rows)
    pred = net.predict(x)
    scores = score(pred).masked_fill(~mask, -torch.inf)
    tasks = []
    for kind in range(3):
        idx = torch.where(kinds == kind)[0]
        if not len(idx):
            raise ValueError("missing decision family")
        grid = []
        for margin in (
            [margins[kind]]
            if margins is not None
            else [0.25, 0.5, 0.75, 1.0, 1.5, 2.0, 3.0, 5.0, 10.0]
        ):
            z = scores[idx].clone()
            z[torch.arange(len(idx)), base[idx]] += margin
            pick = z.argmax(1)
            delta = y[idx, pick] - y[idx, base[idx]]
            grid.append(
                dict(
                    margin=margin,
                    n=len(idx),
                    changes=int((pick != base[idx]).sum()),
                    gained=int((delta[:, 0] > 0).sum()),
                    lost=int((delta[:, 0] < 0).sum()),
                    swing=float(delta[:, 0].sum()),
                    search=float(delta[:, 1].sum()),
                )
            )
        tasks.append(max(grid, key=lambda r: (r["swing"], r["search"], r["margin"])))
    metrics = {}
    for j, key in [(0, "outcome"), (2, "incoming_damage"), (3, "creature_loss")]:
        obs = y[..., j][mask]
        estimate = pred[..., j + 1][mask]
        ref = obs.mean() if prior is None else prior[j]
        metrics[key] = dict(
            rate=float(obs.mean()),
            brier=float((obs - estimate).square().mean()),
            constant=float((obs - ref).square().mean()),
        )
    return dict(tasks=tasks, metrics=metrics)


def export(net, cuts, rows):
    def layer(m):
        return dict(w=m.weight.tolist(), b=m.bias.tolist())

    checks = []
    for k in range(3):
        x = torch.tensor([r[3][r[2]] for r in rows if r[1] == k][:8], dtype=torch.float)
        checks.extend(zip(x.tolist(), net.predict(x).tolist()))
    return dict(
        schema="ironsmith-unified-v1",
        margins=cuts,
        first=layer(net.first),
        second=layer(net.second),
        output=layer(net.output),
        checks=checks,
    )


def fit(base, out, files, games):
    torch.manual_seed(122)
    torch.set_num_threads(1)
    rows, report = read(files)
    train = [r for r in rows if (r[0] // 3) % 7]
    valid = [r for r in rows if not (r[0] // 3) % 7]
    # Every action from a deal stays in the same split.
    gx, gy, ng = real(games, {r[0] for r in rows})
    x, y, mask, _, _ = pack(train)
    net = Evaluator()
    opt = torch.optim.AdamW(net.parameters(), lr=0.003)
    for _ in range(24):
        for i in torch.randperm(len(train)).split(192):
            loss = objective(net(x[i]), y[i], mask[i])
            j = torch.randint(len(gx), (32,))
            loss += 0.08 * F.binary_cross_entropy_with_logits(net(gx[j])[:, 1], gy[j])
            opt.zero_grad()
            loss.backward()
            opt.step()
    prior = y[mask].mean(0)
    calibration = assess(net, valid, prior=prior)
    cuts = [r["margin"] for r in calibration["tasks"]]
    report.update(
        fit=len(train),
        validation=len(valid),
        constructed_games=ng,
        constructed_choices=len(gx),
        prior=prior.tolist(),
        calibration=calibration,
    )
    data = json.loads(base.read_text())
    if (
        any(k in data for k in ("horizon", "academy", "unified"))
        or data["planner"].get("direct") != "agreement-v1"
    ):
        raise ValueError("expected v115")
    data["unified"] = export(net, cuts, valid)
    out.write_text(json.dumps(data, separators=(",", ":"), allow_nan=False))
    return report


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    for key in ("base", "out"):
        p.add_argument(key, type=Path)
    p.add_argument("lessons", nargs="+", type=Path)
    p.add_argument("--games", nargs="+", type=Path, required=True)
    args = p.parse_args()
    print(json.dumps(fit(args.base, args.out, args.lessons, args.games), indent=2))
