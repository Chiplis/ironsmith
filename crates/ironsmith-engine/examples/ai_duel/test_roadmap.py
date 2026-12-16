import json
from pathlib import Path
import tempfile
import unittest
import torch

from league import gate
from roadmap import read
from train_roadmap import Value, distill, pack


class RoadmapTests(unittest.TestCase):
    def test_attention_ignores_padding_and_card_order(self):
        torch.manual_seed(24)
        net = Value()
        glob = [0.0] * 48
        cards = torch.randn(4, 64).tolist()
        one = net(*pack([(glob, cards)]))
        batch = net(*pack([(glob, cards[::-1]), (glob, cards * 2)]))
        torch.testing.assert_close(one, batch[:1])

    def test_student_preserves_visits_but_weights_disagreements(self):
        row = dict(visits=[4, 2], values=[0.1, 0.9], rows=[[], []])
        before, weight = distill(row, 23)
        self.assertEqual(weight, 1.0)
        self.assertGreater(before[0], before[1])
        after, weight = distill(row, 24)
        self.assertGreater(weight, 1.0)
        self.assertGreater(after[1], after[0])
        self.assertAlmostEqual(float(after.sum()), 1.0, places=6)
        with self.assertRaises(ValueError):
            distill(dict(row, visits=[4, 0]), 24)

    def test_gate_requires_complete_paired_results(self):
        manifest = dict(decks=[dict(format="modern", split="test") for _ in range(4)])
        games = [
            dict(
                pair=[0, 1],
                seed=24000000 + i,
                seat=s,
                winner=s,
                mode="tournament",
                error=None,
            )
            for i in range(6)
            for s in (0, 1)
        ]
        with tempfile.TemporaryDirectory() as root:
            f = Path(root) / "arena"

            def score(rows):
                f.write_text("".join(json.dumps(r) + "\n" for r in rows))
                return gate(f, manifest, 1, 6, 0)

            self.assertTrue(score(games)["promote"])
            self.assertFalse(score(games[:-1])["promote"])
            self.assertFalse(
                score(games[:-1] + [dict(games[-1], error="timeout")])["promote"]
            )
            with self.assertRaises(ValueError):
                score(games + [games[0]])
            with self.assertRaises(ValueError):
                list(read([f], True))
            self.assertFalse(score([dict(r, winner=0) for r in games])["promote"])
