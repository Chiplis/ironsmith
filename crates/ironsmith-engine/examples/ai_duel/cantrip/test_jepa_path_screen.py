"""The search screen receives one completed boundary, never a later target."""

import unittest
import numpy as np
from jepa_path_screen import continue_menu, features, calibrate
from jepa_screen_study import additional, report
from jepa_screen_audit import separate
from jepa_path_value import score


class Screen(unittest.TestCase):
    def setUp(self):
        self.x = np.full((3, 3, 5, 3), 0.4)
        self.t = np.zeros((3, 3, 5), bool)
        self.x[0, 1, 0, 2] += 0.01
        self.x[1, 2, 0, 0] += 0.2
        self.x[2, 1:, 0, 0] += 0.0000001

    def test_whole_menu(self):
        x, t = self.x, self.t
        np.testing.assert_array_equal(continue_menu(x, t, "tied"), [1, 1, 0])
        np.testing.assert_array_equal(continue_menu(x, t, "guide"), [0, 1, 0])
        m = dict(w=np.eye(features(x[:, :2, 0, :]).shape[1])[1].tolist(), threshold=1.0)
        self.assertEqual(
            continue_menu(x, t, "learned", m).tolist(), [False, True, False]
        )
        for k in ("tied", "guide", "learned"):
            np.testing.assert_array_equal(
                continue_menu(x, t, k, m),
                continue_menu(x[:, [0, 2, 1]], t[:, [0, 2, 1]], k, m),
            )
        x[2] = 0
        t[2, 0] = True
        for k in ("tied", "guide", "learned"):
            self.assertTrue(continue_menu(x, t, k, m)[2])

    def test_unseen_future_and_inputs(self):
        x, t = self.x, self.t
        m = dict(w=np.ones(features(x[:, :2, 0, :]).shape[1]).tolist(), threshold=1.0)
        for k in ("tied", "guide", "learned"):
            v = continue_menu(x, t, k, m)
            bad = x.copy()
            bad[:, :, 1:] = np.nan
            np.testing.assert_array_equal(continue_menu(bad, t, k, m), v)
        with self.assertRaises(ValueError):
            continue_menu(x, t, "learned", dict(w=[1.0], threshold=0.1))
        with self.assertRaises(ValueError):
            continue_menu(x, t, "unknown")
        x[0, 1, 0, 1] = np.inf
        with self.assertRaises(ValueError):
            continue_menu(x, t, "tied")

    def test_terminal_cost_and_signed_pool(self):
        rng = np.random.default_rng(5678)
        x = rng.uniform(size=(80, 2, 5, 3))
        t = np.zeros((80, 2, 5), bool)
        x[0] = 1
        t[0] = True
        x[1, 1, 2:] = 0.0
        t[1, 1, 2:] = True
        w = rng.normal(size=(5, 3))
        actual = score(x, t, dict(depth=5, weights=w.tolist(), adaptive=False))
        np.testing.assert_allclose(separate(x, t, w), np.diff(actual)[:, 0], atol=1e-12)
        self.assertEqual(additional(t)[:3].tolist(), [0, 6, 8])
        t[1, 1, 4] = False
        with self.assertRaises(ValueError):
            additional(t)

    def test_calibration_and_mask(self):
        n = 400
        rng = np.random.default_rng(32)
        x = rng.uniform(size=(n, 2, 5, 3))
        t = np.zeros((n, 2, 5), bool)
        deep = rng.uniform(-0.2, 0.2, n)
        group = np.repeat(np.arange(100), 4)
        m = calibrate(x, t, group, deep)
        self.assertGreaterEqual(m["kept"] / m["positives"], 0.95)
        self.assertEqual(m["calibration"], 100)
        self.assertEqual(m["fit"], 300)
        self.assertEqual(calibrate(x[:, :, :1], t[:, :, :1], group, deep), m)
        with self.assertRaises(ValueError):
            calibrate(x, t, group, deep * 0)
        mask = np.ones(n, bool)
        d = dict(deal=np.arange(n), group=group, end=t, y=np.tile([0.0, 1.0], (n, 1)))
        summary = report(d, deep, dict(always=mask, tied=~mask))
        self.assertEqual(summary["runs"]["tied"]["net"], 0)
        self.assertEqual(summary["runs"]["always"]["net"], (deep >= 0.032).sum())
        self.assertEqual(summary["runs"]["tied"]["saved"]["mean"], 0.8)


if __name__ == "__main__":
    unittest.main()
