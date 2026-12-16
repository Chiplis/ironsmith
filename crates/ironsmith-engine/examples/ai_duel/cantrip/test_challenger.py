"""Integration checks for a prepared run directory with a fitted challenger."""

from pathlib import Path
import random
import gzip, json, unittest
import numpy as np
import torch

if Path("v124-serving.pt").is_file():
    from build import verify
    from network import model, decode, restore, read, batches, examples
    from search import Host, Inference, Node, backup
    from evaluate import jobs


@unittest.skipUnless(
    Path("v124-serving.pt").exists(),
    "run this test in the prepared challenger directory",
)
class Challenger(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        with gzip.open("teacher/00.json.gz") as f:
            cls.game = json.load(f)[0]
        cls.net = Inference("v124-serving.pt")

    def test_pinned_forward_and_mask(self):
        verify()
        self.assertEqual(self.net.net.config, model.Config(width=32, ffn=128))
        trained = restore("v124.pt")
        x, start, k = decode(self.game["rows"][0]["x"])
        tensors = tuple(t[None] for t in x)
        with torch.no_grad():
            out = self.net.net(*tensors)
            for a, b in zip(out, trained(*tensors), strict=True):
                torch.testing.assert_close(a, b, rtol=0, atol=0)
            value, policy, aux, belief = out
            self.assertEqual(policy.shape, belief.shape)
            self.assertEqual(aux.shape, (1, 2))
            self.assertTrue(value.abs().max() <= 1)
            self.assertEqual(int(policy.softmax(1).count_nonzero()), k)
            self.assertTrue(x[-1][start : start + k].all())
        with self.assertRaises(ValueError):
            self.net([self.game["rows"][0]])

    @torch.no_grad()
    def test_full_validation_export(self):
        trained = restore("v124.pt")
        data = [r for g in read("teacher") if g["seed"] % 100 == 5 for r in examples(g)]
        self.assertTrue(data)
        for b in batches(data, random.Random(3)):
            for a, y in zip(trained(*b[:6]), self.net.net(*b[:6]), strict=True):
                torch.testing.assert_close(a, y, rtol=0, atol=0)

    def test_replay_isolation(self):
        g = self.game
        h = Host("train.json", g["pair"], "115")
        self.addCleanup(h.close)
        row = h.ask("start", g["seed"], 0)
        self.assertIn("error", h.ask("branch", 0, 0))
        self.assertIn("error", h.ask("play", 10000))
        for i, b in enumerate(g["rows"]):
            self.assertNotIn("truth", row)
            self.assertTrue(row.get("x") == b["x"], i)
            self.assertEqual(row["base"], b["base"])
            if i < 4:
                sampled = h.ask("world", i + 1, {})
                self.assertTrue(sampled.get("x") == row["x"], i)
                self.assertGreater(sampled["node"], 0)
                self.assertNotIn("error", h.ask("branch", 0, sampled["node"]))
            row = h.ask("play", row["base"])
        for key in ("life", "turn"):
            self.assertEqual(row[key], g["end"][key])
        self.assertEqual(row["winner"], g["winner"])

    def test_seat_backup(self):
        a, b = [Node({"actor": i}, (0.0, np.array([0.6, 0.4]), {})) for i in [0, 1]]
        backup([(a, 0), (b, 1)], 0.5, 1)
        self.assertEqual(a.s.tolist(), [-0.5, 0.0])
        self.assertEqual(b.s.tolist(), [0.0, 0.5])
        self.assertEqual(a.n.tolist(), [1, 0])

    def test_holdout(self):
        all_jobs = list(jobs())
        self.assertEqual(len({j[-1] for j in all_jobs}), 58)
        self.assertEqual(len({j[2] for j in all_jobs}), 6)


if __name__ == "__main__":
    unittest.main()
