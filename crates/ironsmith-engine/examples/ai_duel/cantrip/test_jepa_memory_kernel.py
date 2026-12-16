import unittest
import numpy as np
from jepa_swing import fit, predict, train
from jepa_memory_kernel import inputs, gram, fit_head, score, estimate, RULES


class Interaction(unittest.TestCase):
    def setUp(self):
        rng = np.random.default_rng(73)
        self.x = rng.normal(size=(60, 2, 4))
        self.h = rng.normal(size=(60, 2, 4))
        self.h[::4] = 0
        self.k = np.arange(60) % 4
        self.y = np.array([1, 1, -1] * 20)
        self.g = np.arange(60) // 2
        self.q = inputs(self.x, self.h, self.k)
        self.a = tuple(v[:40] for v in self.q)
        self.b = tuple(v[40:] for v in self.q)

    def test_explicit_interactions(self):
        for rule in RULES:
            x, h, k = self.q
            if rule == "kind":
                h = np.eye(4)[k, 1:]
            if rule == "current":
                h = h[:, :0]
            design = np.column_stack((x, np.einsum("ij,ik->ijk", x, h).reshape(60, -1)))
            k = gram(self.a, self.a, rule)
            test = gram(self.b, self.a, rule)
            np.testing.assert_allclose(k, design[:40] @ design[:40].T, atol=1e-10)
            coef = fit(design[:40], self.y[:40], 1.0)
            p = estimate(k, self.y[:40], test, 1.0)[0]
            np.testing.assert_allclose(p, predict(design[40:], coef), atol=1e-5)

    def test_matched_current_and_intercept(self):
        x = self.a[0]
        old = train(x, self.y[:40], self.g[:40])
        new = fit_head(self.a, self.y[:40], self.g[:40], "current")
        self.assertEqual(new["penalty"], old["penalty"])
        np.testing.assert_allclose(new["cv"], old["cv"], atol=1e-5)
        np.testing.assert_allclose(
            score(self.b, self.a, new), predict(self.b[0], old["weights"]), atol=1e-5
        )
        result, _ = estimate(np.zeros((60, 60)), self.y, np.zeros((3, 60)), 1.0)
        np.testing.assert_allclose(result, np.log(2), atol=1e-6)

    def test_reverse_and_missing_context(self):
        x, h, k = self.q
        for rule in RULES:
            k0 = gram(self.q, self.q, rule)
            np.testing.assert_allclose(gram((-x, h, k), self.q, rule), -k0)
            np.testing.assert_allclose(k0[k == 0], (x @ x.T)[k == 0])
        with self.assertRaises(ValueError):
            inputs(self.x, self.h, np.zeros(60))
        with self.assertRaises(ValueError):
            gram(self.q, self.q, "future_labels")
        with self.assertRaises(ValueError):
            estimate(-np.eye(3), np.array([-1, 1, 1]), np.zeros((2, 3)), 1.0)


if __name__ == "__main__":
    unittest.main()
