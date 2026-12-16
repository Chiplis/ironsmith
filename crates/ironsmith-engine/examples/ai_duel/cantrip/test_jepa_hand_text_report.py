import unittest, itertools
import numpy as np
from jepa_hand_text_report import problems, complete


class TestCompletion(unittest.TestCase):
    def test_physical_draws(self):
        rates = np.array([1.0, 2.0, 1.5, 0.6])
        copies = np.array([3, 1, 2, 1])
        cards = np.repeat(np.arange(4), copies)
        group = np.zeros(4, dtype=int)
        fixed = np.array([1, 0, 1, 0])
        # Card 2 is familiar. The other names are eligible for concealment.
        q = dict(
            rows=np.array([0]),
            rest=np.array([[1, 3, 0, 0, 0, 0, 0, 0]]),
            task=np.zeros(3, dtype=int),
            candidate=np.array([0, 1, 3]),
            available=np.array([2, 1, 1]),
        )
        ref = np.zeros(4)
        for order in itertools.permutations(range(len(cards)), 3):
            p, remaining = 1.0, rates[cards].sum()
            for i in order:
                p *= rates[cards[i]] / remaining
                remaining -= rates[cards[i]]
            names = cards[list(order)]
            mask = np.flatnonzero(names != 2)
            for i in mask:
                if np.array_equal(np.bincount(np.delete(names, i), minlength=4), fixed):
                    ref[names[i]] += p / len(mask)
        ref = ref[q["candidate"]]
        np.testing.assert_allclose(
            complete(rates, copies, group, q), ref / ref.sum(), atol=1e-12
        )

    def test_uniform_and_exclusions(self):
        meta = np.zeros((4, 8), dtype=int)
        meta[:, 6] = [3, 2, 2, 3]
        ids = np.array([1, 2, 3, 1, 1, 2, 1, 3, 4, 5])
        h = np.array([0, 1, 1, 1, 0, 1, 0, 0, 0, 1])
        copies = np.array([2, 2, 2, 3, 1, 2, 1, 2, 4, 1])
        q = problems(meta, ids, h, copies, [1])
        self.assertEqual(q["rows"].tolist(), [0, 3])
        self.assertEqual(q["rest"][1].sum(), 0)
        probs = complete(
            np.ones(len(ids)), copies, np.repeat(np.arange(4), meta[:, 6]), q
        )
        for i in (0, 1):
            where = q["task"] == i
            expected = q["available"][where]
            np.testing.assert_allclose(probs[where], expected / expected.sum())
            self.assertTrue(where[q["target"][i]])
            self.assertNotEqual(ids[q["candidate"][q["target"][i]]], 1)
