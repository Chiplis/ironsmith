"""Fit the name-free reader (cantrip/reader.rs) from recorded IronSmith menus.

  python3 train_reader.py fit OUT.bin TEXTS.json[,TEXTS.json...] DATA_DIR [DATA_DIR...]

TEXTS.json is `ai_duel card-texts DECKS.json` output (what the reader hashes
in play); a deck file's "cards" source text also works for experiments.

DATA_DIR holds panel.py `games-*.jsonl` rows recorded with
IRONSMITH_READER_RECORD=1 (`menus`). DECKS.json files supply the card source
texts by name ("cards"); card names never reach the model, only hashed words
of their text. Each menu carries one teacher label:

  basilisk  Basilisk's blended logits for every item (soft target)
  ace       Ace's first-world rollout values for its candidates, pilot included
            (listwise target over that subset, temperature TAU)
  pilot     the v115 pilot's move (weak prior, weight PILOT)

Games are split 85/15 by hash; the report gives held-out agreement with each
teacher's best move and how often the reader departs from the pilot.
"""
import hashlib
import json
import math
import random
import struct
import sys
from pathlib import Path

import numpy as np
import torch
import torch.nn as nn

TEXT = 256
ITEM = 48
TAU = 0.03
PILOT = 0.3


def fnv(data: bytes) -> int:
    h = 0xCBF29CE484222325
    for b in data:
        h ^= b
        h = (h * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return h


def text_features(name: str, text: str):
    """Must match reader.rs::text_features."""
    if name:
        text = text.replace(name, "~")
    lower = text.lower()
    tokens, cur = [], []
    for c in lower:
        if c.isalnum() or c in "{}/+-'~":
            cur.append(c)
        elif cur:
            tokens.append("".join(cur))
            cur = []
    if cur:
        tokens.append("".join(cur))
    out = np.zeros(TEXT, dtype=np.float32)

    def add(s):
        h = fnv(s.encode())
        out[h % TEXT] += -1.0 if h >> 63 else 1.0

    for i, t in enumerate(tokens):
        add(t)
        if i + 1 < len(tokens):
            add(f"{t} {tokens[i + 1]}")
    n = float(np.sqrt((out * out).sum()))
    return out / n if n > 0 else out


class Reader(nn.Module):
    def __init__(self, state):
        super().__init__()
        width = state + ITEM + 2 * TEXT
        self.net = nn.Sequential(nn.Linear(width, 128), nn.SiLU(), nn.Linear(128, 64), nn.SiLU(),
                                 nn.Linear(64, 1))

    def forward(self, x):
        return self.net(x).squeeze(-1)


def load_menus(dirs):
    games = []
    for d in dirs:
        for path in sorted(Path(d).glob("games-*.jsonl")):
            for line in path.read_text().splitlines():
                r = json.loads(line)
                if r.get("error") or not r.get("menus"):
                    continue
                menus = [m for seat in r["menus"] if seat for m in seat]
                if menus:
                    games.append((f"{path.name}:{r['seed']}", menus))
    return games


def build(games, texts):
    zero = np.zeros(TEXT, dtype=np.float32)
    rows = []
    for key, menus in games:
        for m in menus:
            if len(m["items"]) < 2:
                continue
            st = np.asarray(m["state"], dtype=np.float32)
            x = np.stack([np.concatenate([st, np.asarray(it["f"], dtype=np.float32),
                                          texts.get(it["o"], zero) if it["o"] else zero,
                                          texts.get(it["s"], zero) if it["s"] else zero])
                          for it in m["items"]])
            n = len(m["items"])
            mask = np.ones(n, dtype=np.float32)
            if m["t"] == "basilisk":
                logits = np.asarray(m["y"], dtype=np.float64)
                if len(logits) != n:
                    continue
                p = np.exp(logits - logits.max())
                target, weight = p / p.sum(), 1.0
            elif m["t"] == "ace":
                q = {int(i): float(v) for i, v in m["y"]}
                if len(q) < 2:
                    continue
                mask = np.zeros(n, dtype=np.float32)
                vals = np.full(n, -1e9)
                for i, v in q.items():
                    mask[i] = 1.0
                    vals[i] = v / TAU
                p = np.exp(vals - vals.max()) * mask
                target, weight = p / p.sum(), 1.0
            else:
                target = np.zeros(n)
                target[m["base"]] = 1.0
                weight = PILOT
            rows.append(dict(key=key, x=x, target=target.astype(np.float32), mask=mask, weight=weight,
                             teacher=m["t"], base=m["base"]))
    return rows


def split(rows):
    held = lambda k: int(hashlib.sha256(k.encode()).hexdigest(), 16) % 100 < 15
    return [r for r in rows if not held(r["key"])], [r for r in rows if held(r["key"])]


def menu_loss(model, r):
    x = torch.from_numpy(r["x"])
    logits = model(x)
    mask = torch.from_numpy(r["mask"])
    logits = logits.masked_fill(mask == 0, -1e9)
    logp = torch.log_softmax(logits, 0)
    t = torch.from_numpy(r["target"])
    return -(t * logp).sum() * r["weight"], logits


def evaluate(model, rows):
    stats = {}
    with torch.no_grad():
        for r in rows:
            loss, logits = menu_loss(model, r)
            s = stats.setdefault(r["teacher"], dict(n=0, loss=0.0, agree=0, departs=0, pilot=0))
            s["pilot"] += int(r["base"] == int(np.argmax(r["target"])))
            s["n"] += 1
            s["loss"] += float(loss) / r["weight"]
            s["agree"] += int(int(torch.argmax(logits)) == int(np.argmax(r["target"])))
            s["departs"] += int(int(torch.argmax(logits)) != r["base"])
    return {k: dict(n=v["n"], loss=round(v["loss"] / v["n"], 4), agree=round(v["agree"] / v["n"], 4),
                    departs=round(v["departs"] / v["n"], 4), pilot_agree=round(v["pilot"] / v["n"], 4)) for k, v in stats.items()}


def write(path, model, state):
    params = []
    for layer in model.net:
        if isinstance(layer, nn.Linear):
            params += layer.weight.detach().numpy().astype("<f4").ravel().tolist()
            params += layer.bias.detach().numpy().astype("<f4").ravel().tolist()
    Path(path).write_bytes(b"ISREADR1" + struct.pack("<I", state) + struct.pack(f"<{len(params)}f", *params))


def fit(out, decks, dirs, epochs=12, seed=0):
    torch.manual_seed(seed)
    random.seed(seed)
    texts = {}
    for d in decks:
        data = json.loads(Path(d).read_text())
        # A deck file ("cards": source text) or an `ai_duel card-texts` dump
        # (name -> the exact compiled text reader.rs hashes in play).
        for name, text in data.get("cards", data).items():
            texts.setdefault(name, text_features(name, text))
    games = load_menus(dirs)
    rows = build(games, texts)
    train, held = split(rows)
    state = rows[0]["x"].shape[1] - ITEM - 2 * TEXT
    model = Reader(state)
    opt = torch.optim.AdamW(model.parameters(), lr=1e-3, weight_decay=1e-4)
    best, best_state, stale = math.inf, None, 0
    report = dict(games=len(games), menus=len(rows), train=len(train), held=len(held),
                  teachers={t: sum(r["teacher"] == t for r in rows) for t in ("basilisk", "ace", "pilot")})
    for epoch in range(epochs):
        model.train()
        random.shuffle(train)
        for i in range(0, len(train), 64):
            opt.zero_grad()
            loss = sum(menu_loss(model, r)[0] for r in train[i:i + 64]) / len(train[i:i + 64])
            loss.backward()
            opt.step()
        model.eval()
        ev = evaluate(model, held)
        total = sum(v["loss"] * v["n"] for v in ev.values()) / max(1, sum(v["n"] for v in ev.values()))
        print(f"epoch {epoch} held {json.dumps(ev)}", file=sys.stderr, flush=True)
        if total < best - 1e-4:
            best, best_state, stale = total, {k: v.clone() for k, v in model.state_dict().items()}, 0
        else:
            stale += 1
            if stale >= 3:
                break
    model.load_state_dict(best_state)
    report["held"] = evaluate(model, held)
    # Generalization: menus from other decks, never trained on.
    import os
    if os.environ.get("READER_EVAL_DIRS"):
        other = build(load_menus(os.environ["READER_EVAL_DIRS"].split(",")), texts)
        report["unseen_decks"] = evaluate(model, other)
    write(out, model, state)
    print(json.dumps(report, indent=1))


if __name__ == "__main__":
    if len(sys.argv) >= 5 and sys.argv[1] == "fit":
        fit(sys.argv[2], sys.argv[3].split(","), sys.argv[4:])
    elif sys.argv[1:2] == ["hash"]:
        # Parity check with reader.rs: print the nonzero text features.
        x = text_features(sys.argv[2], sys.argv[3])
        print(json.dumps({int(i): round(float(x[i]), 6) for i in np.nonzero(x)[0]}))
    else:
        sys.exit(__doc__)
