import unittest
import numpy as np
from jepa_distill import (
    ballot,
    comparison,
    encode,
    fit,
    predict,
    ridge,
    training_targets,
)
from jepa_swing import Panel


class TestDistill(unittest.TestCase):
    def setUp(self):
        self.y = np.array([[0, 1], [1, 1], [1, 0]], float)
        self.x = np.full((3, 2, 9, 3), 0.5)
        self.end = np.zeros(self.x.shape[:3], bool)

    def test_pair_order(self):
        self.x[:, 1, :5] = 0.8
        t = training_targets(self.y, self.x, self.end)
        np.testing.assert_allclose(t[:, 0], [1, 0, -1])
        np.testing.assert_allclose(t[:, 1], [0.65, 0.15, -0.35])
        np.testing.assert_allclose(
            training_targets(self.y[:, ::-1], self.x[:, ::-1], self.end[:, ::-1]), -t
        )

    def test_terminal_padding(self):
        self.end[0, 0, 3:] = True
        with self.assertRaises(ValueError):
            training_targets(self.y, self.x, self.end)
        self.x[0, 0, 3:] = 0
        self.assertAlmostEqual(training_targets(self.y, self.x, self.end)[0, 1], 0.6)
        self.end[0, 0, 5] = False
        with self.assertRaises(ValueError):
            training_targets(self.y, self.x, self.end)

    def test_five_only(self):
        t = training_targets(self.y, self.x, self.end)
        self.x[:, :, 5:] = 1
        np.testing.assert_equal(t, training_targets(self.y, self.x, self.end))

    def test_inputs(self):
        z = np.arange(90.0).reshape((3, 3, 10))
        v = encode(z, np.zeros((3, 2)))
        np.testing.assert_allclose(encode(-z, np.ones((3, 2))), -v)
        np.testing.assert_allclose(np.linalg.norm(v, axis=-1), 1)

    def test_penalty(self):
        x = np.array([[-1.0], [0.0], [1.0]])
        y = np.column_stack([x, x + 2])
        w = ridge(x, y, 2.0)
        np.testing.assert_allclose(w, [[0, 2], [0.5, 0.5]])
        np.testing.assert_allclose(predict(x, w), [[-0.5, 1], [0, 1], [0.5, 1]])

    def test_matched_folds(self):
        g = np.repeat(np.arange(7), 3)
        y = np.tile([1, -1, 0], 7)
        x = y[:, None]
        w, res = fit(x, np.column_stack([y, y, y]), g)
        self.assertEqual(res["penalties"], [0.1] * 3)
        np.testing.assert_allclose(w[:, 0], w[:, 1])
        with self.assertRaises(ValueError):
            fit(x, np.column_stack([y, y, y]), g % 4)

    def test_pair_uncertainty(self):
        y = np.array([1, -1, 0, 0])
        p = Panel(y, np.array([1, 1, 2, 2]), np.arange(4))
        self.assertEqual(
            comparison(p, y, np.zeros(4)), {"delta": -0.5, "interval95": [-1.0, 0.0]}
        )

    def test_choices(self):
        v = np.array([1, 1, 1, 1, 0], bool)
        f = np.array([1, 0, 1, 0, 0], bool)
        s = np.array([1, 1, 0, 0, 0], bool)
        score = np.array([-0.1, 0.032, 0.0, 0.05, 0.5])
        res = ballot(v, f, s, score)
        np.testing.assert_equal(res["direct"], [0, 0, 0, 1, 0])
        np.testing.assert_equal(res["resolve"], [1, 1, 0, 0, 0])
        with self.assertRaises(ValueError):
            ballot(~v, f, s, score)
