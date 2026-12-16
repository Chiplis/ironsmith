"""Partial early-turn observations derived from anonymous 17Lands draft replays.

Only Foundations (FDN) is a training source. These examples omit decklists,
card identities on the battlefield and priority history. Unknown inputs are
zero. Use these for policy supervision only, never as game outcome labels.
"""

import json
import torch
from torch import nn
from torch.nn import functional as F
from train_roadmap import pack


def encode(f):
    x = [0.0] * 64
    for i, key in enumerate(
        [
            "mana_value",
            "power",
            "toughness",
            "type.creature",
            "type.land",
            "type.instant",
            "type.sorcery",
            "type.artifact",
            "type.enchantment",
            "type.planeswalker",
        ]
    ):
        x[16 + i] = f.get(key, 0.0) / (6 if i < 3 else 1)
    for k, v in sorted(f.items()):
        h = 2166136261
        for b in k.encode():
            h = ((h ^ b) * 16777619) % (2**32)
        x[26 + h % 38] += max(-4, min(4, v)) * (0.25 if h >> 31 == 0 else -0.25)
    return x


def project(r, cards):
    x = [0.0] * 48
    x[0], x[10] = [z / 20 for z in r["life"]]
    x[1], x[11] = len(r["hand"]) / 7, r["other"] / 7
    x[3], x[13] = [n / 8 for n in r["creatures"]]
    x[44], x[46] = r["mana"] / 6, r["turn"] / 10
    state = [x[k] for k in (0, 10, 1, 11, 3, 13)]
    t = []
    for name in r["hand"]:
        z = cards[name].copy()
        z[1] = z[6] = 1.0
        z[12] = float(z[16] <= x[44])
        z[13:15] = z[17:19]
        t.append(z)
    for seat in (1.0, -1.0):
        z = [0.0] * 64
        z[6] = seat
        z[15] = 1.0
        t.append(z)
    a = []
    for name in r["options"]:
        if name not in r["hand"]:
            raise ValueError("alternative outside hand")
        z = cards[name]
        row = state + [0.0] * 22
        row[10] = 1.0
        row[15:18] = z[16:19]
        row[18:20] = [-1.0, 1.0]
        a.append(row + z)
    if len(a) < 2 or not 0 <= r["picked"] < len(a):
        raise ValueError("bad menu")
    return ((x, t), a, r["picked"])


def load(folder, code):
    features = json.loads((folder / f"{code}-features.json").read_text())
    rows = json.loads((folder / f"{code}-choices.json").read_text())["data"]
    cards = {k: encode(v) for k, v in features.items()}
    return [project(r, cards) for r in rows]


def batch(net, items):
    pos, actions, y = zip(*items)
    a = nn.utils.rnn.pad_sequence(
        [torch.tensor(v, dtype=torch.float32) for v in actions], batch_first=True
    )
    mask = (
        torch.arange(a.shape[1])[None, :]
        < torch.tensor([len(x) for x in actions])[:, None]
    )
    _, p, _, _ = net.heads(net.representation(*pack(pos)), a)
    return p.masked_fill(~mask, -1e9), torch.tensor(y)


def loss(net, items):
    return F.cross_entropy(*batch(net, items))


@torch.no_grad()
def evaluate(net, folder, code, old):
    items = load(folder, code)
    features = json.loads((folder / f"{code}-features.json").read_text())
    data = json.loads((folder / f"{code}-choices.json").read_text())["data"]
    w = torch.tensor(old["input"])
    b = torch.tensor(old["bias"])
    out = torch.tensor(old["output"])

    def incumbent(rows):
        return F.linear(rows.clamp(-6, 6), w, b).relu() @ out

    for inp, y in old["checks"]:
        if abs(incumbent(torch.tensor(inp)).item() - y) > 2e-4:
            raise ValueError("incumbent mismatch")

    def credit(s, y):
        mask = s == s.amax(1, keepdim=True)
        return mask.gather(1, y[:, None]).flatten() / mask.sum(1)

    credits = []
    for j in range(0, len(items), 96):
        chunk = items[j : j + 96]
        p, y = batch(net, chunk)
        raw = []
        for (_, actions, _), r in zip(chunk, data[j : j + 96], strict=True):
            raw.append(
                torch.tensor(
                    [
                        a[:28] + [features[n].get(k, 0.0) for k in old["columns"]]
                        for a, n in zip(actions, r["options"], strict=True)
                    ]
                )
            )
        score = incumbent(nn.utils.rnn.pad_sequence(raw, batch_first=True))
        credits.append(
            torch.stack(
                (credit(p, y), credit(score.masked_fill(p == -1e9, -1e9), y)), 1
            )
        )
    scores = torch.cat(credits).double()
    # Resample whole drafts so several choices in one game do not get
    # treated as independent evidence. A player may appear in more than one draft.
    _, ids = torch.tensor([r["draft"] for r in data]).unique(return_inverse=True)
    n = int(ids.max()) + 1
    sums = torch.zeros(n, dtype=torch.float64).index_add_(
        0, ids, scores[:, 0] - scores[:, 1]
    )
    counts = ids.bincount()
    rng = torch.Generator().manual_seed(101022)
    delta = []
    for _ in range(40):
        draw = torch.randint(n, (50, n), generator=rng)
        delta.append(sums[draw].sum(1) / counts[draw].sum(1))
    ci = torch.cat(delta).quantile(torch.tensor([0.025, 0.975], dtype=torch.float64))
    return dict(
        n=len(items),
        drafts=n,
        agreement=float(scores[:, 0].mean()),
        baseline=float(scores[:, 1].mean()),
        delta_ci95=ci.tolist(),
    )
