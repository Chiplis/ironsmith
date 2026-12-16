"""Check the independent matched-model audit with hand-computed examples."""

from copy import deepcopy
import unittest
import numpy as np
from jepa_scale_audit import review


class ScaleAudit(unittest.TestCase):
    def setUp(self):
        self.keys = {101: 0, 201: 1}
        self.rows = np.array(
            [[0, 101, 1, 0.5, 0], [0, 101, 0, 0, 0.5], [1, 201, -1, 0, 0.5]]
        )
        self.stats = dict(
            rows=3,
            deals=2,
            matchups=2,
            rescues=1,
            harms=1,
            jepa=dict(
                rescued_ranked=1,
                harms_ranked=0,
                selected=1,
                rescues=1,
                harms=0,
                net=1,
                distinct_rescue_deals=1,
                mse=1.25 / 3,
            ),
            control=dict(
                rescued_ranked=0,
                harms_ranked=0,
                selected=2,
                rescues=0,
                harms=1,
                net=-1,
                distinct_rescue_deals=0,
                mse=3.5 / 3,
            ),
            mse=dict(difference=-0.75, interval95=[-1.25, -0.5]),
            net_per_pair=dict(difference=2 / 3, interval95=[0.5, 1.0]),
        )

    def test_matchup_bootstrap_and_disagreements(self):
        s = review(self.rows, self.keys, self.stats)
        self.assertEqual(
            s,
            dict(
                rows=3,
                matchups=2,
                different=3,
                helped=2,
                hurt=0,
                neutral_changes=1,
                net=2.0,
            ),
        )

    def test_bad_schedule_targets_and_scores(self):
        for col, x in [(0, 1), (1, 102), (1, 101.1), (2, 0.2), (3, np.nan), (4, 1.1)]:
            with self.subTest(col=col, x=x), self.assertRaises(ValueError):
                a = self.rows.copy()
                a[0, col] = x
                review(a, self.keys, self.stats)

    def test_metrics_and_intervals_are_recomputed(self):
        for name, key, x in [
            ("control", "net", 0),
            ("jepa", "rescues", 0),
            ("jepa", "mse", 0),
            ("net_per_pair", "difference", 0),
            ("mse", "interval95", [-1, 0]),
        ]:
            with self.subTest(name=name, key=key), self.assertRaises(ValueError):
                stats = deepcopy(self.stats)
                stats[name][key] = x
                review(self.rows, self.keys, stats)
