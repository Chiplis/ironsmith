"""Integration checks for a v125 run. No checkpoints are changed."""

from pathlib import Path
import unittest

if Path("bridge/0002.json.gz").exists():
    import torch
    from scale125 import load, records, batch, objective, model, restore
    from search import Host
    from network import loss, decode


@unittest.skipUnless(
    Path("bridge/0002.json.gz").exists(), "requires a prepared v125 data directory"
)
class Scaling(unittest.TestCase):
    def test_live_replay(self):
        for i in (0, 2):
            g = load(i, "bridge")[0]
            h = Host("train.json", g["pair"], "115", "serve-full125")
            self.addCleanup(h.close)
            row = h.ask("start", g["seed"], 0)
            self.assertIn("error", h.ask("branch", 0, 0))
            w = h.ask("world", 15, {})
            self.assertTrue(w.get("x") == row["x"])
            for j, r in enumerate(g["rows"]):
                self.assertNotIn("truth", row)
                self.assertTrue(row.get("x") == r["x"], (i, j))
                self.assertEqual(row["base"], r["base"])
                row = h.ask("finish" if j == 2 else "play", row["base"])
            self.assertEqual(row["winner"], g["winner"])
            for k in ["turn", "life"]:
                self.assertEqual(row[k], g["end"][k])
            self.doCleanups()

    def test_original_opponent_keeps_original_wire(self):
        g = load(2, "bridge")[0]
        h = Host("train.json", g["pair"], "115", "serve")
        self.addCleanup(h.close)
        m = Host("train.json", g["pair"], "115", "mixed-full125")
        self.addCleanup(m.close)
        row = h.ask("start", g["seed"], 0)
        previous = m.ask("start", g["seed"], 1 - row["actor"])
        self.assertTrue(row["x"] == previous["x"])
        new = m.ask("start", g["seed"], row["actor"])
        self.assertIn("events", new)
        self.assertNotIn("events", previous)

    def test_vectorized_objective(self):
        examples = list(records(load(2, "bridge")[0]))[:16] + list(
            records(load(1, "experts16")[0])
        )
        b = batch(examples, 128)
        net = model.build(
            model.Config(width=32, ffn=128, q_head=True),
            restore("v124.pt").table.numpy(),
        )
        ref, _ = loss(net, b)
        fast, _ = objective(net, b)
        torch.testing.assert_close(ref, fast)
        for i, (raw, r, _) in enumerate(examples):
            single, _, _ = decode(raw.hex())
            for a, z in zip(single, b[:6]):
                torch.testing.assert_close(a, z[i, : len(a)])
            if r["events"]:
                self.assertTrue((b[0][i] == 6).any() or raw[2] == 128)
        self.assertTrue(b[-3].isfinite().any())


if __name__ == "__main__":
    unittest.main()
