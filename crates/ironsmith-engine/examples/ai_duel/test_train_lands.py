import unittest

import numpy as np

from land_replays import menu
from train_lands import credit, interval, learn, objective, pack


class LandPolicyTests(unittest.TestCase):
    def test_draw_and_reconciliation(self):
        row = dict(
            lands_played="B",
            cards_drawn="B",
            cards_discarded="",
            cards_tutored="",
            creatures_cast="C",
            non_creatures_cast="",
            eot_user_cards_in_hand="A",
            eot_user_lands_in_play="D|B",
            on_play=True,
            turn=2,
        )
        self.assertEqual(menu(["C", "A"], ["D"], row), (["A", "B", "C"], "B"))
        for key, value in [
            ("cards_drawn", "B|C"),
            ("cards_tutored", "C"),
            ("cards_discarded", "C"),
            ("turn", 1),
            ("eot_user_cards_in_hand", "C"),
            ("eot_user_lands_in_play", "B"),
        ]:
            self.assertIsNone(menu(["C", "A"], ["D"], {**row, key: value}))

    def test_masked_gradient(self):
        a, b, c = ([x] + [0.0] * 17 for x in [1.0, 0.0, -2.0])
        data = [
            ([a, b], [1, 1], 0, 0, False, 1),
            ([c, b, a], [3, 2, 1], 2, 1, False, 2),
        ]
        x, p, y, _ = pack(data)
        w = np.linspace(0.1, 0.5, 18)

        def f(w):
            return objective(w, x, p, y, 0.002)

        _, grad = f(w)
        for i, e in enumerate(np.eye(18) * 1e-5):
            self.assertAlmostEqual(
                (f(w + e)[0] - f(w - e)[0]) / 2e-5, grad[i], places=6
            )
        self.assertGreater(learn(data)[0], 0)

    def test_ties_and_draft_resampling(self):
        scores = np.array([[2, 2, -np.inf], [2, 1, 2]])
        y = np.array([1, 2])
        prior = np.array([[1, 2, -np.inf], [2, 3, 2]])
        np.testing.assert_equal(credit(scores, y, prior), [1.0, 0.5])
        np.testing.assert_equal(credit(scores, y), [0.5, 0.5])
        np.testing.assert_equal(
            interval(np.array([-1.0, 1.0, 0.5]), np.array([7, 7, 7])), [1 / 6, 1 / 6]
        )
