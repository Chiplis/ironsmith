import unittest
import numpy as np
import torch
from jepa_hand_player import Memory, WeightedHost, tensor
from jepa_hand_sampler import align, Rates
from jepa_hand_refit import split


def frame(t, seat=1, x="ab"):
    return dict(turn=t, actor=seat, x=x, ask="Priority", base=0)


class TestMemory(unittest.TestCase):
    def test_memory(self):
        mem = Memory(1)
        for t in range(1, 6):
            mem.observe(frame(t, x="ee"))
            self.assertEqual(mem.views(frame(t, x="bb"))[-1], (t, "bb"))
        self.assertEqual(
            mem.views(frame(5, x="dd")), [(2, "ee"), (3, "ee"), (4, "ee"), (5, "dd")]
        )
        self.assertEqual(mem.views(frame(7)), [(7, "ab")])

    def test_access(self):
        mem = Memory(1)
        mem.observe(frame(3))
        for row in (
            frame(2),
            frame(3, 0),
            {**frame(3), "node": 1},
            *(
                {**frame(3), f: None}
                for f in (
                    "truth",
                    "winner",
                    "seed",
                    "end",
                    "pair",
                    "label",
                    "sampled_opponent",
                    "outcome",
                )
            ),
        ):
            with self.assertRaises(ValueError):
                mem.observe(row)

    def test_sampling(self):
        class Host:
            def ask(self, *args):
                return args

        prior = {"Swamp": 3.0}
        h = WeightedHost(Host(), prior)
        for action in ("paths", "path_begin"):
            self.assertEqual(
                h.ask(action, 5, [2, 6], 9, {}), (action, 5, [2, 6], 9, prior)
            )
        self.assertEqual(h.ask("path_until", 5, 3), ("path_until", 5, 3))
        with self.assertRaises(ValueError):
            h.ask("path_begin", 5, [2, 6], 9, {"Island": 1.0})
        for cmd in ("play", "watch", "start", "branch", "world"):
            with self.assertRaises(ValueError):
                h.ask(cmd)

    def test_same_fit_and_game(self):
        rng = np.random.default_rng(693)
        examples = [
            dict(
                complete=True,
                names=np.array(cards),
                x=rng.normal(size=(len(cards), 5)).astype(np.float16),
            )
            for cards in ([40, 81], [92, 40], [81, 40, 92], [81, 92, 40, 100])
        ]
        meta = []
        count = 0
        for turn, obs in enumerate(examples, 2):
            size = len(obs["names"])
            meta.append([0, 0, 123, 0, turn, count, size, 1])
            count += size
        a = torch.tensor(
            align(np.array(meta), np.concatenate([v["names"] for v in examples]))[-4:]
        )
        b = torch.tensor(
            np.pad(np.vstack([v["x"] for v in examples]), ((1, 0), (0, 0))),
            dtype=torch.float32,
        )
        x, links = tensor(examples)
        torch.testing.assert_close(b[a], x[links])
        model = Rates(5)
        torch.testing.assert_close(model(b, a), model(x, links))

    def test_split(self):
        jobs = [
            dict(pair=p)
            for p in [(1, i + 2) for i in range(396)] + [(i + 2, 1) for i in range(396)]
        ]
        ids, held = split(jobs)
        self.assertEqual(len(ids), 384)
        self.assertEqual(len(held), 112)
        self.assertFalse(any(i % 396 >= 192 for i in ids))
        jobs[300] = dict(pair=[2, 1])
        with self.assertRaises(ValueError):
            split(jobs)
