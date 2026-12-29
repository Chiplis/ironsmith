import gzip
import json
from pathlib import Path
import unittest

import numpy as np

from belief_report import summarize
from duels import schedule


def pair(seed, winners):
    return [dict(seed=seed, pair=[0, 1], seat=i, winner=w, error=None,
                 belief=[[1, 6, 1], [0, 0, 0]][::1-2*i])
            for i, w in enumerate(winners)]


class BeliefArenaTest(unittest.TestCase):
    def test_frozen_action_prediction(self):
        path = Path(__file__).with_name("belief-action.json.gz")
        with gzip.open(path) as src:
            model = json.load(src)
        self.assertEqual(model["schema"], "duel-action-v1")
        x, expected = model["check"]
        weights = np.array(model["w"])
        self.assertEqual(weights.shape, (32, 272))
        hidden = np.maximum(0, weights @ x + model["b"])
        logit = hidden @ model["v"] + model["c"]
        self.assertAlmostEqual(1 / (1 + np.exp(-logit)), expected, places=5)

    def test_same_winner_on_both_seats_splits(self):
        report = summarize(pair(2, [1, 1]))
        self.assertEqual(report["split"], 1)
        self.assertEqual(report["ci"], [0.5, 0.5])
        self.assertEqual(report["probes_worlds_changes"], [2, 12, 2])

    def test_partial_pairs_do_not_enter_paired_score(self):
        rows = pair(2, [0, 1]) + pair(4, [1, None])
        rows[-1]["error"] = "timeout"
        report = summarize(rows)
        self.assertEqual(report["scheduled"], 4)
        self.assertEqual(report["losses"], 1)
        self.assertEqual(report["errors"], 1)
        self.assertEqual(report["score"], 1.)

    def test_refuses_challenger_on_ui_seat(self):
        rows = pair(2, [0, 1])
        rows[1]["belief"][0][0] = 1
        with self.assertRaises(ValueError):
            summarize(rows)

    def test_disjoint_deals(self):
        seeds = [seed for first in (713000000, 714000000, 715000000)
                 for seed, _ in schedule(8, first, 2)]
        self.assertEqual(len(set(seeds)), 384)
        self.assertTrue(all(seed % 2 == 0 for seed in seeds))
