"""Prove pruning preserves a prefix, and stops reuse at a changed decision."""

import os
from pathlib import Path
import unittest

import numpy as np

import test_jepa_triage_player as player
from jepa_frontier import load
from jepa_features import digest
from jepa_joint_screen import rescore, parent, old_plan
from jepa_triage_player import audit_game


class JointTest(unittest.TestCase):
    def example(self, advantage):
        x = np.full((2, 12, 9, 3), 0.50)
        x[:, 1, 0] = 0.40
        x[:, 1, 1:] = 0.5 + advantage
        choice, d, w, _ = player.SwitchTest().duel(x, cutoff=-0.11)
        w["screen"]["cutoff"] = 0
        audit_game(d, old_plan(w))
        return choice, d, w

    def test_prune_matches_live(self):
        choice, d, w = self.example(0)
        self.assertEqual(choice, 0)
        revised, skipped, index = rescore(d, w)
        self.assertIsNone(index)
        self.assertEqual(skipped, [3])
        self.assertEqual(audit_game(revised, w)["turns"], 12)
        x = np.full((2, 12, 9, 3), 0.5)
        x[:, 1, 0] = 0.4
        self.assertEqual(revised, player.SwitchTest().duel(x, cutoff=0)[1])

    def test_stop_at_change(self):
        choice, d, w = self.example(0.4)
        self.assertEqual(choice, 1)
        d["probes"].append({})
        self.assertEqual(rescore(d, w), (None, [3], 3))

    def test_cannot_drop_skip(self):
        _, d, w = self.example(0.4)
        p = d["probes"][0]
        p["trials"][1] = dict(salt=p["trials"][1]["salt"], error="long priority window")
        p["chosen"] = 0
        d["cost"] = {"paired": 1, "long priority window": 1}
        audit_game(d, old_plan(w))
        self.assertEqual(rescore(d, w), (None, [3], 3))

    @unittest.skipUnless(os.getenv("JEPA_JOINT"), "needs original v66 evidence")
    def test_verified_parent(self):
        a = Path(os.environ["JEPA_JOINT"])
        g = load(a / "dev/settings.json")["games"][0]
        weights = dict(
            screen=load(a / "triage/weights/settings.json")["rules"]["switch"],
            controller=load(a / "extension/weights/settings.json")["model"],
        )
        plan = digest(a / "triage-dev/settings.json")
        for seat in (0, 1):
            d, _, old, _ = parent(a, 0, seat, g, plan, weights)
            new, pruned, idx = rescore(d, weights)
            self.assertIsNone(idx)
            self.assertEqual(pruned, [] if not seat else [18, 24, 26, 43])
            cost = audit_game(new, weights)
            self.assertLessEqual(cost["turns"], old["turns"])
            self.assertEqual(new["changes"], d["changes"])
            with self.assertRaises(ValueError):
                parent(a, 0, seat, g, "wrong", weights)


if __name__ == "__main__":
    unittest.main()
