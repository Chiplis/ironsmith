"""Leakage, budget and native menu invariants for breadth versus depth."""

import unittest
import numpy as np
from unittest.mock import patch
from jepa_triage import calibrate, extend, priority, design
from jepa_breadth import options
from test_jepa_extension import fixture


class TriageTest(unittest.TestCase):
    def test_same_action_must_qualify(self):
        x = np.full((1, 3, 1, 3), 0.5)
        x[:, 1] += 5e-8
        x[:, 2] -= 0.08
        t = np.zeros(x.shape[:3], bool)
        w = np.zeros(design(x, t).shape[1])
        w[1] = 4.0
        c = np.zeros_like(w)
        c[0] = 1.0
        rule = dict(rule="switch", w=w, cost=c, cutoff=0.45)
        self.assertGreater(priority(x, t, rule)[0], rule["cutoff"])
        self.assertFalse(extend(x, t, rule)[0])
        self.assertTrue(extend(x, t, dict(rule, gate="legacy"))[0])
        with self.assertRaises(ValueError):
            extend(x, t, dict(rule, gate="unknown"))
        x[:, 2] = 0.6
        self.assertTrue(extend(x, t, rule)[0])
        x[:, 2] = 0
        t[:, 2] = True
        self.assertTrue(extend(x, t, rule)[0])

    def test_multi_option_union(self):
        rng = np.random.default_rng(6901)
        x = rng.random((160, 5, 1, 3))
        x[:, 1] = x[:, 0]
        t = np.zeros(x.shape[:3], bool)
        t[::7, 3] = True
        x[::7, 3] = 0
        size = design(x, t).shape[1]
        c = np.zeros(size)
        c[0] = 1.0
        rule = dict(rule="switch", w=rng.standard_normal(size), cost=c, cutoff=0.5)
        for m in (rule, dict(rule="guide", cutoff=0.0)):
            standalone = np.stack(
                [extend(x[:, [0, i]], t[:, [0, i]], m) for i in range(1, x.shape[1])]
            )
            self.assertTrue(np.array_equal(extend(x, t, m), standalone.any(0)))

    def test_no_later_inputs(self):
        x, t, _ = fixture()
        size = design(x, t).shape[1]
        model = dict(
            rule="rescue",
            w=np.linspace(-0.3, 0.6, size),
            cost=np.ones(size),
            cutoff=0.1,
        )
        orig = priority(x, t, model)
        x[:, :, 1:] = np.nan
        t[:, :, 1:] = True
        self.assertTrue(np.allclose(orig, priority(x, t, model)))
        self.assertTrue(
            np.allclose(orig, priority(x[:, [0, 2, 1]], t[:, [0, 2, 1]], model))
        )
        model["cost"][1] = np.inf
        with self.assertRaises(ValueError):
            extend(x, t, model)

    def test_any_rival_and_terminal(self):
        x, t, _ = fixture()
        m = dict(rule="guide", cutoff=0.08)
        self.assertEqual(extend(x, t, m).tolist(), [False, True, True, True])
        m["cutoff"] = -10
        self.assertFalse(extend(x, t, m)[0])
        m["cutoff"] = 1.0
        x[0, 1] = 0
        t[0, 1] = True
        self.assertEqual(extend(x, t, m).tolist(), [True, False, False, False])

    def test_threshold(self):
        y = np.array([0.3, 0.1, 0.2, 0.2, 0.9])
        yes = np.array([1, 1, 1, 1, 0], bool)
        forced = np.array([0, 1, 0, 0, 0], bool)
        c = np.ones((5, 2), int)
        f = c * np.array([2, 4])
        r = c * np.array([4, 3])
        # All four eligible previews cost four. One mandatory extension and
        # one optional extension fit, but the tied pair would exceed prompts.
        cutoff, issue = calibrate(y, yes, forced, yes & ~forced, c, f, r)
        self.assertEqual(cutoff, 0.3)
        self.assertEqual(issue["used"], [6, 10])
        with self.assertRaises(ValueError):
            calibrate(y, yes, forced, yes & ~forced, c, f, c)

    def test_bounded(self):
        row = dict(x="040000031000", base=2, actor=0, ask="ChooseTarget")
        primary, role, extra, all_moves = options(row)
        self.assertTrue(primary == all_moves[:6] and not role and not extra)
        self.assertEqual(len(set(all_moves)), 11)
        self.assertNotIn(row["base"], all_moves)
        for key in ("truth", "seed", "end", "winner", "sampled_opponent", "node"):
            with self.assertRaises(ValueError):
                options(dict(row, **{key: 1}))

    def test_duplicate(self):
        row = dict(x="040000031000", base=2, actor=0, ask="ChooseTarget")
        with patch("jepa_breadth.candidates", return_value=("land", [1])):
            with self.assertRaises(ValueError):
                options(row)


if __name__ == "__main__":
    unittest.main()
