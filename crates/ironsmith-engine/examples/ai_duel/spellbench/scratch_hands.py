"""Recover only the original seven cards of each self-play seat for offline training."""

import json, argparse
from pathlib import Path
from collections import defaultdict
import torch
from scratch import Arena, actor, read, play, schedule, atomic


def hands(decks, pair, seed, ordered):
    assert not seed % 2
    mask = (1 << 64) - 1
    for i in pair:
        main = decks[i]["main"]
        names = [n for n in (sorted(main) if ordered else main) for _ in range(main[n])]
        assert len(names) == 60
        for j in range(59, 0, -1):
            seed = (seed + 0x9E3779B97F4A7C15) & mask
            z = ((seed ^ (seed >> 30)) * 0xBF58476D1CE4E5B9) & mask
            z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & mask
            k = (z ^ (z >> 31)) % (j + 1)
            names[j], names[k] = names[k], names[j]
        yield names[-7:][::-1]


class Capture(Arena):
    def __init__(self, *args):
        super().__init__(*args)
        self.first = {}

    def predict(self, requests):
        for _, hist, key, s, (obs, row) in requests:
            if not hist[s]:
                assert [a[1].index(1) for a in obs["actions"]] == [13, 12]
                self.first[key, s] = [name for z, name, *_ in obs["cards"] if z == 1]
        super().predict(requests)


def verify(source, dest):
    jobs = [
        [1400000000 + i * 2, p] for i, (_, p) in enumerate(schedule(8, 1400000000, 1))
    ]
    model = actor(source / "12000.pt")
    cards = read(source / "12000.pt")["state"]["cards"]
    games, s, _ = play(
        source,
        model,
        cards,
        jobs,
        {i: ["live"] * 2 for i, p in jobs},
        {},
        5,
        False,
        Capture,
    )
    assert all(not g["error"] for g in games)
    decks = json.loads((source / "pool.json").read_text())["decks"]
    for ordered in [True, False]:
        n = sum(
            s.first[i, j] == hand
            for i, p in jobs
            for j, hand in enumerate(hands(decks, p, i, ordered))
        )
        print(ordered, n, flush=True)
        if n == 128:
            atomic(dest, dict(ordered=ordered, checked=n))
            return
    raise AssertionError("native opening mismatch")


if __name__ == "__main__":
    torch.set_num_threads(1)
    p = argparse.ArgumentParser()
    p.add_argument("source", type=Path)
    p.add_argument("dest", type=Path)
    verify(**vars(p.parse_args()))
