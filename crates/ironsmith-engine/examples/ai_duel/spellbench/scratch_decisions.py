"""Aggregate greedy choices by visible source and destination on independent deals."""

import torch, json
from pathlib import Path
from collections import Counter, defaultdict
from scratch import Arena, play, schedule, actor, read, atomic


class Decisions(Arena):
    def __init__(self, *args):
        super().__init__(*args)
        self.decisions = defaultdict(Counter)

    def predict(self, requests):
        super().predict(requests)
        for conn, hist, key, s, (obs, row) in requests:
            k = self.samples[key][-1][1]
            opts = obs["actions"]
            cards = obs["cards"]
            acts = [f.index(1) for _, f in opts]
            a = acts[k]

            def name(i):
                return cards[i - 1][1] if i else "-"

            (obj, other), f = opts[k]
            if a in (7, 8, 9):
                source = name(other)
                if not other and len(hist[s]) >= 2:
                    i, prev = hist[s][-2]
                    if prev[4] or prev[5]:
                        source = next((n for n, j in self.cards.items() if j == i), "-")
                group = "target " + source
                target = [
                    (
                        "own creature"
                        if obj and cards[obj - 1][2][0]
                        else "enemy creature"
                    ),
                    "self",
                    "opponent",
                ][a - 7]
                self.decisions[group][target] += 1
            if a in (4, 5):
                self.decisions["cast"][name(obj)] += 1
            if 0 in acts:
                for i in set(name(u[0]) for u, f in opts if f[4] or f[5]):
                    self.decisions["offered"][i] += 1
                    if a == 0:
                        self.decisions["passed"][i] += 1
            if a == 10:
                self.decisions["objects"][name(obj)] += 1


def audit(root, n):
    jobs = [
        [1410000000 + 2 * i, p] for i, (_, p) in enumerate(schedule(8, 1410000000, 4))
    ]
    path = root / f"{n}.pt"
    games, s, _ = play(
        root,
        actor(path),
        read(path)["state"]["cards"],
        jobs,
        {i: ["live"] * 2 for i, p in jobs},
        {},
        6,
        False,
        Decisions,
    )
    assert all(not g["error"] for g in games)
    atomic(root / f"decisions-v2-{n}.json", s.decisions)


if __name__ == "__main__":
    import sys

    torch.set_num_threads(1)
    audit(Path(sys.argv[1]), sys.argv[2])
