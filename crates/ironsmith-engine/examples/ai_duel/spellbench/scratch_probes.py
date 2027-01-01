"""Measure policy changes on fixed random-play observations. No gradient path."""

import argparse
from collections import Counter, defaultdict
import gzip
import json

import numpy as np
import torch

from scratch import Arena, actor, read, pack, play, atomic, schedule, encode, Path

VALIDATION = 1650000000


class Capture(Arena):
    def __init__(self, *args):
        super().__init__(*args)
        self.observations = defaultdict(list)

    def predict(self, requests):
        for _, hist, seed, seat, (obs, row) in requests:
            acts = [a[1].index(1) for a in obs["actions"]]
            group = None
            if 2 in acts and 0 in acts and not any(a not in (0, 2) for a in acts):
                name = obs["cards"][obs["actions"][acts.index(2)][0][0] - 1][1]
                group = "pass_vs_" + name
                positive = 0
            elif 15 in acts:
                positive = 15
                own = obs["actions"][acts.index(15)][1]
                enemies = [
                    (f, flags)
                    for z, _, f, flags, _ in obs["cards"]
                    if z == 2 and f[1] and f[9] and not f[8]
                ]
                if not enemies:
                    group = "attack_clear"
                else:
                    group = "attack_contested"
                    # Vanilla matchups only. Do not label keyword interactions as forced trades.
                    idx = obs["actions"][acts.index(15)][0][0]
                    if (
                        idx
                        and not any(obs["cards"][idx - 1][3][:11])
                        and any(
                            not any(flags[:11])
                            and f[16] >= own[43] - own[46]
                            and f[17] - f[20] > own[42]
                            for f, flags in enemies
                        )
                    ):
                        group = "attack_bad_trade"
            elif 17 in acts:
                positive = 17
                group = "block"
            elif 12 in acts and not hist[seat]:
                positive = 12
                group = "mulligan_" + str(
                    sum(z == 1 and bool(f[10]) for z, _, f, *_ in obs["cards"])
                )
            if group:
                self.observations[seed].append(
                    (
                        group,
                        obs,
                        [(int(n), f.tolist()) for n, f in hist[seat][-6:]],
                        acts.index(positive),
                    )
                )
        super().predict(requests)


def capture(root, workers):
    path = root / "validation.jsonl.gz"
    if path.exists():
        raise FileExistsError(path)
    jobs = [[s, p] for s, p in schedule(8, VALIDATION, 1)]
    cards = read(root / "0.pt")["state"]["cards"]
    games, server, _ = play(
        root,
        actor(root / "0.pt"),
        cards,
        jobs,
        {s: ["random", "random"] for s, p in jobs},
        {},
        workers,
        False,
        Capture,
    )
    atomic(root / "validation-games.json", games)
    part = path.with_suffix(".partial")
    with gzip.open(part, "wt") as stream:
        for g in games:
            if not g["error"]:
                for item in server.observations[g["seed"]]:
                    stream.write(json.dumps(item) + "\n")
    part.replace(path)


@torch.inference_mode()
def probe(root, n):
    net = actor(root / f"{n}.pt")
    cards = read(root / "0.pt")["state"]["cards"]
    with gzip.open(root / "validation.jsonl.gz", "rt") as f:
        data = [
            (key, encode(obs, hist, cards), i)
            for key, obs, hist, i in map(json.loads, f)
        ]
    data.sort(key=lambda x: len(x[1][0]))
    table = defaultdict(list)
    for start in range(0, len(data), 64):
        chunk = data[start : start + 64]
        logits, _ = net(*pack([v[1] for v in chunk], "cpu"))
        probs = logits.softmax(-1).numpy()
        for p, (key, row, i) in zip(probs, chunk, strict=True):
            slot = row[3] + i
            table[key].append((float(p[slot]), int(p.argmax() == slot)))
    result = {
        key: dict(
            count=len(rows),
            probability=float(np.mean(rows, 0)[0]),
            greedy=float(np.mean(rows, 0)[1]),
        )
        for key, rows in sorted(table.items())
    }
    atomic(root / f"probe-{n}.json", result)
    print(
        n,
        {
            k: (r["count"], round(r["probability"], 3), round(r["greedy"], 3))
            for k, r in result.items()
        },
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("root", type=Path)
    parser.add_argument("checkpoints", nargs="+", type=int)
    parser.add_argument("--workers", default=4, type=int)
    args = parser.parse_args()
    torch.set_num_threads(1)
    if not (args.root / "validation.jsonl.gz").exists():
        capture(args.root, args.workers)
    for n in args.checkpoints:
        probe(args.root, n)
