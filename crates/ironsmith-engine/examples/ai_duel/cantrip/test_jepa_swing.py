import unittest
import numpy as np
from jepa_swing import fit, train, features, predict, loss, select, Panel


class Direction(unittest.TestCase):
    def test_signed(self):
        rng = np.random.default_rng(23)
        d = rng.normal(size=(6, 3, 8))
        q = rng.uniform(-1, 1, (6, 2))
        for k in ("action", "future", "score"):
            x = features(d, q, k)
            np.testing.assert_allclose(x, -features(-d, -q, k))
            self.assertTrue((np.linalg.norm(x, axis=1) <= 1.000001).all())
        with self.assertRaises(ValueError):
            features(d, np.full((6, 2), np.nan), "score")

    def test_distinct(self):
        a = np.ones((2, 3, 3))
        b = a.copy()
        b[:, 0] *= -1
        q = np.zeros((2, 2))
        np.testing.assert_array_equal(
            features(a, q, "future"), features(b, q, "future")
        )
        np.testing.assert_array_equal(
            features(a, q, "action"), -features(b, q, "action")
        )
        np.testing.assert_array_equal(
            features(a, q, "future"), features(a, q + 1, "future")
        )

    def test_intercept(self):
        x = np.zeros((6, 4))
        y = np.array([1, 1, -1, -1, -1, -1])
        np.testing.assert_allclose(predict(x, fit(x, y, 1)), np.log(0.5), atol=1.0e-6)

    def test_best_direction(self):
        x = np.arange(-6, 7)[:, None]
        y = np.sign(x[:, 0])
        keep = y != 0
        b = fit(x[keep], y[keep], 1.0)
        p = predict(x, b)
        self.assertTrue(np.all(p[keep] * y[keep] > 0))
        self.assertLess(loss(p[keep], y[keep]).mean(), 0.25)
        with self.assertRaises(ValueError):
            fit(x, y, 1.0)

    def test_cv(self):
        rng = np.random.default_rng(28)
        d = rng.normal(size=(96, 4))
        g = np.repeat(np.arange(24), 4)
        y = np.tile([-1, 1, 0, 0], 24)
        spec = train(d, y, g)
        d[y == 0] = 100.0
        self.assertEqual(spec, train(d, y, g))

    def test_tie(self):
        first = np.array([0, 1, 0, 1, 1, 0], bool)
        second = np.array([1, 0, 0, 1, 0, 1], bool)
        p = np.array([1.0, 1, 1, -1, -1, 0.0])
        for rule, result in [
            ("direct", [1, 1, 1, 0, 0, 0]),
            ("veto", [1, 1, 0, 0, 0, 0]),
            ("resolve", [1, 1, 0, 1, 0, 0]),
        ]:
            np.testing.assert_array_equal(select(first, second, p, rule), result)

    def test_deals(self):
        y = np.array([1.0, 1, -1, -1])
        g = np.array([1, 1, 2, 2])
        p = Panel(y, g, g)
        vote = p.vote(y > 0, np.zeros(4, bool))
        self.assertEqual(
            (vote["rescues"], vote["rescued_deals"], vote["net"]), (2, 1, 2)
        )
        self.assertEqual(p.compare(y, -y)["interval95"], [-1.0, -1.0])
        with self.assertRaises(ValueError):
            p.diff(np.ones(5))
