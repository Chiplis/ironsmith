"""Test the staged controller without letting it inspect a later observation."""

import unittest
import numpy as np
from jepa_long_paths import prompts
from jepa_extension import (
    work,
    features,
    relevance,
    evaluate,
    horizon,
    threshold,
    fit_controller,
)


def model(n):
    return dict(depth=n, adaptive=False, weights=np.zeros((n, 3)).tolist())


def fixture():
    x = np.full((4, 3, 9, 3), 0.4)
    x[1, 1, 0, 0] = 0.7
    x[2, 2, :3] = 0.5
    x[3, 0, 1:] = 1.0
    x[3, 1:, 2:] = 0.0
    end = np.zeros(x.shape[:3], bool)
    end[3, 0, 1:] = True
    end[3, 1:, 2:] = True
    x[3, 1, 0, 0] = 0.6
    z = features(x, end, model(3))
    w = np.zeros(z.shape[-1])
    w[1] = 1.0
    return x, end, dict(short=model(3), long=model(9), weights=w, cutoff=0.81)


class ExtensionTests(unittest.TestCase):
    def test_cost(self):
        _, t, _ = fixture()
        self.assertTrue(
            np.array_equal(work(t, np.ones_like(t, int), 9)[:, 0], [27, 27, 27, 8])
        )
        self.assertTrue(
            np.array_equal(
                work(t, np.ones_like(t, int), np.array([1, 3, 9, 9]))[:, 0],
                [3, 9, 27, 8],
            )
        )
        self.assertTrue(
            np.array_equal(work(t, np.full(t.shape, 20), 9)[:, 2], [1, 1, 1, 1])
        )
        with self.assertRaises(ValueError):
            work(t, np.ones_like(t, int), 7)

    def test_realized_prompt_counts(self):
        line = dict(rows=[dict(turn=t) for t in [1, 2, 2, 2, 4, 5]])
        self.assertEqual(prompts(line, 2, 1, 3).tolist(), [2, 0, 1])
        with self.assertRaises(ValueError):
            prompts(line, 2, 3, 3)

    def test_stop(self):
        x, t, p = fixture()
        h, v = evaluate(x, t, p)
        self.assertEqual(h.tolist(), [1, 3, 9, 3])
        self.assertEqual(v[0].tolist(), [0.4] * 3)
        self.assertEqual(v[3].tolist(), [1, 0, 0])
        x[0, :, 1:] = np.nan
        x[1, :, 3:] = np.nan
        # The online horizon() call requires all three boundaries. A one-turn
        # rejection happens before this call, while three-turn stops can hide all later rows.
        self.assertTrue(np.allclose(evaluate(x[1:], t[1:], p)[1], v[1:]))

    def test_future_independence(self):
        x, t, p = fixture()
        h = horizon(x, t, p)
        x[:, :, 3:] = np.nan
        self.assertTrue(np.array_equal(h, horizon(x, t, p)))
        with self.assertRaises(ValueError):
            evaluate(x, t, p)
        with self.assertRaises(ValueError):
            features(x, t, model(9))

    def test_permutation_and_terminal(self):
        x, t, p = fixture()
        other = [0, 2, 1]
        h, v = evaluate(x, t, p)
        hh, vv = evaluate(x[:, other], t[:, other], p)
        self.assertTrue(np.array_equal(h, hh))
        self.assertTrue(np.allclose(v[:, other], vv))
        self.assertTrue(np.all(relevance(x, t, p["short"], p["weights"])[3:] == -1))
        with self.assertRaises(ValueError):
            relevance(x, t, p["short"], [1])

    def test_budget_ties(self):
        base = np.array([[1, 1, 0]] * 4)
        extra = base * 3
        limit = base * 2
        cutoff, s = threshold(np.array([0.31, 0.31, 0.65, -1]), base, extra, limit)
        self.assertEqual(cutoff, 0.65)
        self.assertEqual(s["extended"], 1)
        with self.assertRaises(ValueError):
            threshold(np.ones(4), base, extra, base)

    def test_malformed_training(self):
        x, t, p = fixture()
        with self.assertRaises(ValueError):
            fit_controller(x, t, t, t[:, 0, 0], p["short"], p["long"])


if __name__ == "__main__":
    unittest.main()
