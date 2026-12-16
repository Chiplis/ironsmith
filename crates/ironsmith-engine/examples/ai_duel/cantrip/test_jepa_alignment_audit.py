"""Checks on tied ranks, two independent budgets and an independent score calculation."""

import unittest
import numpy as np
from jepa_alignment_audit import ranked, direction, first_scores, predict


class RankingTest(unittest.TestCase):
    def test_ties_and_excluded(self):
        score = np.array([0.2, 0.1, 0.1, 1.0])
        allowed = np.array([True, True, True, False])
        extra = np.array([[2, 6], [2, 5], [3, 5], [1, 1]])
        for room in ([6, 10], [4, 15]):
            for ids in (np.arange(4), np.array([2, 1, 3, 0])):
                p = ranked(score[ids], allowed[ids], extra[ids], np.array(room))
                np.testing.assert_allclose(p, np.array([1, 0.4, 0.4, 0])[ids])

    def test_exact_budget(self):
        r = np.random.default_rng(69071)
        for n in (1, 3, 30, 400):
            extra = r.integers(0, 120, (n, 2))
            index = r.integers(0, n, (n,))
            need = r.integers(0, 2, n).astype(bool)
            for f in [0, 0.1, 0.5, 0.75, 1]:
                room = extra[need].sum(0) * f
                p = ranked(index, need, extra, room)
                self.assertTrue(np.all(p[~need] == 0))
                self.assertTrue(np.all(p @ extra <= room + 1e-6))
                if (p[need] < 1).any():
                    self.assertLess(min(abs(p @ extra - room)), 1e-6)
                    self.assertTrue(
                        (
                            p[need][np.argsort(-index[need])][1:]
                            <= p[need][np.argsort(-index[need])][:-1]
                        ).all()
                    )
                self.assertTrue(((0 <= p) & (p <= 1)).all())

    def test_zeros(self):
        priorities = np.array([3.0, 2.0, 1.0])
        extra = np.array([[0.0, 0.0], [0.0, 7.0], [3.0, 0.0]])
        all_needed = np.ones(3, bool)
        np.testing.assert_array_equal(
            ranked(priorities, all_needed, extra, np.array([0.0, 7.0])), [1, 1, 0]
        )
        with self.assertRaises(ValueError):
            ranked(priorities, all_needed, extra, np.array([2.0, -1.0]))
        with self.assertRaises(ValueError):
            ranked(priorities, all_needed, -extra, np.zeros(2))

    def test_geometry(self):
        v = np.array(
            [
                [[2.0, 0.0], [3.0, 0.0], [-1.0, 0.0]],
                [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]],
            ]
        )
        self.assertTrue(np.isfinite(direction(v)).all())
        np.testing.assert_array_equal(direction(v)[0], [1, -1, 1, 1, 2, 3, -1, 2, -2])
        np.testing.assert_array_equal(direction(v)[1], np.zeros(9))

    def test_live_inputs(self):
        from jepa_alignment_study import probabilities, extra
        from jepa_triage import design

        r = np.random.default_rng(777)
        x = r.random((40, 2, 9, 3))
        x[1, 1, 0] = x[1, 0, 0]
        t = np.zeros(x.shape[:3], bool)
        base, tied = first_scores(x)
        np.testing.assert_allclose(design(x, t), base, rtol=0, atol=1e-12)
        self.assertEqual(np.flatnonzero(tied).tolist(), [1])
        data = dict(
            control=r.random((40, 23)).astype(np.float32),
            magnitude=r.random((40, 7)).astype(np.float32),
            deltas=r.random((40, 3, 128)).astype(np.float32),
            plain=base,
        )
        for name in ("plain", "scores", "magnitude", "aligned"):
            n = extra(data, name).shape[1]
            m = dict(
                name=name,
                mean=r.random(n).tolist(),
                scale=(0.4 + r.random(n)).tolist(),
                weights=r.random(n + base.shape[1]).tolist(),
                cost=r.random(base.shape[1]).tolist(),
            )
            np.testing.assert_allclose(
                predict(base, data, m), probabilities(data, m), rtol=0, atol=1e-10
            )


if __name__ == "__main__":
    unittest.main()
