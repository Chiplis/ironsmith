"""Expert-iteration round for the guide-long evaluator.

The shipped heads were fitted to outcomes of v115 self-play. This script
refits them to outcomes of games in which *both* seats ran the guide search
(`ai_duel guide-data`), i.e. the improved policy, and writes a file in the
ISGUIDE1 format that `guide:...:VALUE.bin` loads natively.

  python3 train_guide_value.py fit GUIDE.bin OUT.bin DATA_DIR [DATA_DIR ...]

Each DATA_DIR holds panel.py `games-*.jsonl` rows with `samples`
({turn, seat, y, x[224]}). Whole games are split 80/20 by hash for early
stopping; the report compares the old and new heads on held-out games.
The four position heads read x[:119], the three race heads all 224 inputs;
the player blends 0.65 x mean(position) + 0.35 x mean(race).
"""

import hashlib
import json
import struct
import sys
from pathlib import Path

import numpy as np
import torch
from torch import nn

POSITION, RACE = 119, 224
WIDTHS = [POSITION] * 4 + [RACE] * 3
MAGIC = b"ISGUIDE1"


class Head(nn.Module):
    def __init__(self, width):
        super().__init__()
        self.width = width
        self.a = nn.Linear(width, 64)
        self.b = nn.Linear(64, 32)
        self.norm = nn.LayerNorm(32, eps=1e-5)
        self.c = nn.Linear(32, 1)

    def forward(self, x):
        h = nn.functional.silu(self.a(x[:, : self.width]))
        return self.c(self.norm(self.b(h))).squeeze(-1)

    def flat(self):
        parts = [self.a.weight, self.a.bias, self.b.weight, self.b.bias,
                 self.norm.weight, self.norm.bias, self.c.weight, self.c.bias]
        return torch.cat([p.detach().reshape(-1) for p in parts]).float()

    def load_flat(self, v):
        i = 0
        for p in [self.a.weight, self.a.bias, self.b.weight, self.b.bias,
                  self.norm.weight, self.norm.bias, self.c.weight, self.c.bias]:
            n = p.numel()
            p.data.copy_(torch.tensor(v[i:i + n], dtype=torch.float32).reshape(p.shape))
            i += n
        assert i == len(v)


def size(width):
    return 64 * (width + 1) + 32 * 65 + 2 * 32 + 33


def probes():
    x1 = np.array([((i % 17) - 7) / 8 for i in range(RACE)], dtype=np.float32)
    return torch.tensor(np.stack([np.zeros(RACE, np.float32), x1]))


def read(path):
    data = Path(path).read_bytes()
    assert data.startswith(MAGIC), "wrong guide format"
    off, heads = len(MAGIC), []
    for w in WIDTHS:
        n = size(w)
        vals = struct.unpack_from(f"<{n + 2}f", data, off)
        off += (n + 2) * 4
        h = Head(w)
        h.load_flat(vals[:n])
        with torch.no_grad():
            got = torch.sigmoid(h(probes())).numpy()
        assert np.allclose(got, vals[n:], atol=1e-5), "reference scores differ"
        heads.append(h)
    return heads, data[off:]


def write(path, heads, roles):
    out = bytearray(MAGIC)
    for h in heads:
        with torch.no_grad():
            ref = torch.sigmoid(h(probes())).numpy().astype(np.float32)
        v = h.flat().numpy().astype("<f4")
        out += v.tobytes() + ref.astype("<f4").tobytes()
    out += roles
    Path(path).write_bytes(bytes(out))


def load(dirs):
    games = []
    for d in dirs:
        for f in sorted(Path(d).glob("games-*.jsonl")):
            for line in f.read_text().splitlines():
                r = json.loads(line)
                if r.get("samples") and not r.get("error"):
                    games.append(r)
    return games


def tensors(games):
    x = np.array([s["x"] for g in games for s in g["samples"]], dtype=np.float32)
    y = np.array([s["y"] for g in games for s in g["samples"]], dtype=np.float32)
    return torch.tensor(x), torch.tensor(y)


def evaluate(heads, x, y):
    with torch.no_grad():
        p = [torch.sigmoid(h(x)) for h in heads]
        blend = 0.65 * torch.stack(p[:4]).mean(0) + 0.35 * torch.stack(p[4:]).mean(0)
        blend = blend.clamp(1e-4, 1 - 1e-4)
        bce = -(y * blend.log() + (1 - y) * (1 - blend).log()).mean().item()
        brier = ((blend - y) ** 2).mean().item()
        decisive = (y != 0.5)
        acc = ((blend[decisive] > 0.5) == (y[decisive] > 0.5)).float().mean().item()
    return dict(bce=round(bce, 4), brier=round(brier, 4), accuracy=round(acc, 4))


def fit(guide, out, dirs, epochs=40, seed=0):
    torch.manual_seed(seed)
    heads, roles = read(guide)
    games = load(dirs)
    key = lambda g: int(hashlib.sha256(f"{g['pair']}:{g['seed']}".encode()).hexdigest(), 16) % 5
    train = [g for g in games if key(g) != 0]
    held = [g for g in games if key(g) == 0]
    xt, yt = tensors(train)
    xv, yv = tensors(held)
    before = evaluate(heads, xv, yv)
    for h in heads:
        opt = torch.optim.Adam(h.parameters(), lr=3e-4, weight_decay=1e-5)
        best, best_state, stale = float("inf"), h.flat(), 0
        for _ in range(epochs):
            perm = torch.randperm(len(xt))
            for i in range(0, len(perm), 512):
                idx = perm[i:i + 512]
                loss = nn.functional.binary_cross_entropy_with_logits(h(xt[idx]), yt[idx])
                opt.zero_grad()
                loss.backward()
                opt.step()
            with torch.no_grad():
                v = nn.functional.binary_cross_entropy_with_logits(h(xv), yv).item()
            if v < best - 1e-5:
                best, best_state, stale = v, h.flat(), 0
            else:
                stale += 1
                if stale >= 4:
                    break
        h.load_flat(best_state.numpy())
    after = evaluate(heads, xv, yv)
    write(out, heads, roles)
    read(out)  # round-trip the reference scores
    print(json.dumps(dict(games=len(games), train_rows=len(xt), held_rows=len(xv),
                          held_games=len(held), before=before, after=after), indent=1))


if __name__ == "__main__":
    if len(sys.argv) >= 5 and sys.argv[1] == "fit":
        fit(sys.argv[2], sys.argv[3], sys.argv[4:])
    else:
        sys.exit(__doc__)
