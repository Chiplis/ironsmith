import unittest
from itertools import combinations
from collections import Counter
import numpy as np
from scipy import sparse
from jepa_opening_cards import (
    Model,
    basis,
    counts,
    matrix,
    fit,
    contrast,
    deviation,
    duel_pairs,
    ARMS,
    PENALTY,
)


class TestCards(unittest.TestCase):
    def setUp(self):
        self.list = {"x": 12, "y": 36, "z": 12}
        self.h = {"actor": 0, "redraw": False, "hand": list("yyzzzyx")}

    def test_centered(self):
        v = deviation(self.h, self.list, True)
        self.assertAlmostEqual(sum(v[k] for k in v if len(k) == 1), 0)
        self.assertAlmostEqual(sum(v[k] for k in v if len(k) == 2), 0)
        self.assertAlmostEqual(v["y", "z"], 9 - 21 * 36 * 12 / 1770)
        self.assertAlmostEqual(v["z", "z"], 3 - 21 * 66 / 1770)
        self.assertAlmostEqual(v["x",], 1 - 12 * 7 / 60)
        self.assertEqual(
            v, deviation(dict(self.h, hand=self.h["hand"][::-1]), self.list, True)
        )
        all_pairs = counts(list(Counter(self.list).elements()), True)
        self.assertEqual(sum(n for k, n in all_pairs.items() if len(k) == 2), 1770)

    def test_invalid(self):
        for h in (
            dict(self.h, seed=123),
            dict(self.h, redraw=1),
            dict(self.h, kept=[]),
            dict(self.h, hand=["b"] * 7),
        ):
            with self.assertRaises(ValueError):
                deviation(h, self.list)
        with self.assertRaises(ValueError):
            deviation(self.h, {"x": 1, "y": 58, "z": 1})

    def test_unseen(self):
        keys = [("x",)]
        m = matrix(
            [(self.h, self.list), (dict(self.h, redraw=True), self.list)], keys, False
        )
        np.testing.assert_allclose(m.toarray(), [[-0.4], [0]])
        m = matrix([(self.h, self.list)], [("q",)], False)
        self.assertEqual(m.nnz, 0)

    def test_contrast(self):
        z = np.array([[1, 2], [0, 5], [8, 2], [1, 0], [1, 0], [4, 5]])
        l, r = np.array([1, 0]), np.array([0, 2])
        correct = np.array([[6, 5], [4, 2]])
        np.testing.assert_array_equal(contrast(z, l, r), correct)
        np.testing.assert_array_equal(
            contrast(sparse.csr_matrix(z), r, l).toarray(), -correct
        )

    def test_groups(self):
        g = dict(
            seed=np.arange(5),
            order=[[1, 2], [1, 2], [2, 1], [2, 1], [1, 2]],
            group=[1, 1, 1, 1, 3],
            winner=np.array([0, 1, 1, 1, 0]),
        )
        l, r = duel_pairs(g)
        self.assertEqual(list(zip(l, r)), [(0, 1)])
        with self.assertRaises(ValueError):
            duel_pairs(dict(g, seed=[1] * 5))

    def test_offset(self):
        x = np.array([[2.0], [-1.0]])
        y = np.array([1.0, -1.0])
        w = fit(x, np.zeros(2), y)
        self.assertTrue(0 < w[0] < 2 / PENALTY)
        np.testing.assert_allclose(w, fit(-x, np.zeros(2), -y))
        self.assertLess(fit(x, y * 4, y)[0], w[0])

    def test_control(self):
        m = Model(["x", "y", "z"], np.eye(3), [self.list])
        offers = [(dict(self.h, redraw=True), self.list)]
        heads = {k: np.ones(m.features(offers, k).shape[1]) for k in ARMS}
        pred = m.predict(offers, np.zeros(1), heads)
        self.assertTrue(all(float(z[0]) == 0 for z in pred.values()))
