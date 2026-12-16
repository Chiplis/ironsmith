"""Information boundaries, symmetric pooling and matched trajectory checks."""

import unittest
import numpy as np
from jepa_path_value import (
    control,
    inputs,
    prepare,
    pooling,
    init,
    objective,
    fit,
    score,
)
from jepa_paths import timeline


class Trajectory(unittest.TestCase):
    def test_finish_during_boundary_turn(self):
        line = {"end": {"turn": 7, "winner": 0}, "turns": [dict(turn=7, x=["a", "b"])]}
        lookup = lambda s, i: (s, i)
        self.assertEqual(
            timeline(line, 6, 1, lookup, 3), [(("b", 1), ("a", 0)), (-1, -1), (-1, -1)]
        )
        self.assertEqual(timeline(line, 7, 0, lookup, 2), [(-1, -1)] * 2)

    def test_no_early_terminal_label_for_missing_turn(self):
        for end in (
            dict(turn=7, winner=1),
            dict(error="timeout"),
            dict(turn=7, error="timeout"),
        ):
            with self.assertRaises(ValueError):
                timeline(dict(turns=[], end=end), 6, 0, None)


class Pool(unittest.TestCase):
    def setUp(self):
        self.rng = np.random.default_rng(126)
        self.x = self.rng.random((23, 4, 5, 3))
        self.t = np.zeros((23, 4, 5), bool)
        self.x[:3, 0, 2:] = 1
        self.t[:3, 0, 2:] = True
        self.w = self.rng.normal(size=init(3, True).shape)
        self.model = dict(depth=3, adaptive=True, weights=self.w.tolist())

    def test_move_order_and_exact_result(self):
        v = score(self.x, self.t, self.model)
        self.assertTrue(np.isfinite(v).all() and (v >= 0).all() and (v <= 1).all())
        np.testing.assert_array_equal(v[:3, 0], 1)
        index = [2, 0, 3, 1]
        np.testing.assert_allclose(
            v[:, index],
            score(self.x[:, index], self.t[:, index], self.model),
            atol=1e-12,
        )
        np.testing.assert_allclose(
            1 - v, score(1 - self.x, self.t, self.model), atol=1e-12
        )

    def test_future_cannot_change_model_input(self):
        v = score(self.x, self.t, self.model)
        self.x[:, :, 3:] = np.nan
        self.t[:, :, 3:] = ~self.t[:, :, 3:]
        np.testing.assert_array_equal(v, score(self.x, self.t, self.model))
        with self.assertRaises(ValueError):
            inputs(self.x, self.t, 5)

    def test_terminal_no_earlier_weight_and_ties(self):
        v, t = inputs(self.x, self.t, 3)
        a = pooling(self.w, prepare(v, t, True))
        np.testing.assert_array_equal(a[:3, :2], 0.0)
        np.testing.assert_allclose(a.sum((1, 2)), 1)
        x = self.x.copy()
        x[:, 1] = x[:, 2]
        s = score(x, self.t, self.model)
        np.testing.assert_array_equal(s[:, 1], s[:, 2])

    def test_terminal_must_be_stable(self):
        self.x[0, 0, 3] = 0
        with self.assertRaises(ValueError):
            inputs(self.x, self.t, 5)
        self.x[0, 0, 3] = 1
        self.t[0, 0, 4] = False
        with self.assertRaises(ValueError):
            inputs(self.x, self.t, 5)
        self.t[0, 0, 4] = True
        self.x[0, 0, 3, 1] = 0.8
        with self.assertRaises(ValueError):
            inputs(self.x, self.t, 5)

    def test_control_never_counts_a_delayed_outcome_early(self):
        near = control(self.x, self.t, 1, "last")
        np.testing.assert_array_equal(near, self.x[:, :, 0, 0])
        two = control(self.x, self.t, 3, "two")
        np.testing.assert_array_equal(two[:3], self.x[:3, :, 2, 0])
        np.testing.assert_allclose(two[3:], self.x[3:, :, [0, 2], 0].mean(2))
        np.testing.assert_allclose(
            control(self.x, self.t, 3, "uniform")[3:], self.x[3:, :, :3].mean((2, 3))
        )

    def test_gradient(self):
        v, t = inputs(self.x[:, :2], self.t[:, :2], 3)
        delta = v[:, 1] - v[:, 0]
        y = self.rng.integers(-1, 2, size=len(v))
        for adaptive in (False, True):
            features = prepare(v, t, adaptive)
            w = self.w if adaptive else self.w[:3]
            f = lambda w: objective(w, features, delta, y, 0.01)
            actual = f(w)[1]
            diff = np.zeros_like(w)
            for k in np.ndindex(w.shape):
                d = np.zeros_like(w)
                d[k] = 1e-5
                diff[k] = (f(w + d)[0] - f(w - d)[0]) / 2e-5
            np.testing.assert_allclose(diff, actual, atol=1e-8)

    def test_learns_predictive_channel(self):
        n = 160
        x = self.rng.random((n, 2, 3, 3))
        y = self.rng.choice([-1, 1], n)
        t = np.zeros((n, 2, 3), bool)
        x[:, 0, 1, 2] = (1 - y) / 2
        x[:, 1, 1, 2] = (1 + y) / 2
        for adaptive in (False, True):
            m = fit(x, t, y, np.arange(n) // 10, 3, adaptive)
            pred = score(x, t, m)
            self.assertTrue(np.all((pred[:, 1] - pred[:, 0]) * y > 0.9))
        with self.assertRaises(ValueError):
            fit(x, t, y, np.zeros(n), 3, True)


if __name__ == "__main__":
    unittest.main()
