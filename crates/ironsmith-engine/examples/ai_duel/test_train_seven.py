import unittest
from copy import deepcopy
import numpy as np
from train_seven import fit, stats
from opening_transfer import first, schedule, audit


class OpeningModelTest(unittest.TestCase):
    def test_fit_uses_decisions_and_keeps_separable_weights_finite(self):
        x = np.array([[1.0, 0.0], [0.0, 1.0]] * 10)
        y = np.array([1, 0] * 10)
        w = fit(x, y)
        self.assertTrue(np.all(np.isfinite(w)))
        self.assertTrue(w[0] > 0 > w[1])
        self.assertTrue(np.array_equal(w, fit(x[::-1], y[::-1])))

    def test_balanced_scores_expose_constant_predictions(self):
        s = stats([True] * 9 + [False], [True] * 10)
        self.assertEqual(s["accuracy"], 0.9)
        self.assertEqual(s["balanced"], 0.5)
        self.assertEqual(s["correct_mull"], 0)

    def setUp(self):
        self.data = dict(
            decks=[
                dict(split="test", style=k, main={k: 60}, format="modern")
                for k in ["combo", "aggro"]
            ]
        )
        self.rows = []
        for i, pair in enumerate(schedule(self.data, 1)):
            screens = []
            games = []
            for p in [0, 1]:
                seed = first(1, i, p)
                screens.append(
                    [
                        dict(seed=seed + 2 * j, seat=p, redraw=[False, j > 0])
                        for j in range(3)
                    ]
                )
                for seat in [2, p]:
                    ev = [{}, {}]
                    ev[p]["mulligans"] = int(seat == p)
                    games.append(
                        dict(
                            seed=seed + 2,
                            seat=seat,
                            pair=pair,
                            probe=0,
                            winner=p if seat == p else 1 - p,
                            error=None,
                            events=ev,
                        )
                    )
            self.rows.append(dict(meta=[], pair=pair, screen=screens, games=games))

    def test_earliest_disagreement_requires_actual_redraw_and_same_seed(self):
        self.assertEqual(
            audit(self.data, self.rows, [], 1, 3)["groups"]["all"]["gain"], 4
        )
        for key, value in [
            ("seed", first(1, 0, 0) + 4),
            ("events", [{}, {}]),
            ("seat", 2),
        ]:
            rows = deepcopy(self.rows)
            rows[0]["games"][1][key] = value
            with self.assertRaises(ValueError):
                audit(self.data, rows, [], 1, 3)

    def test_missing_list_or_mislabelled_opponent_fails(self):
        with self.assertRaises(ValueError):
            audit(self.data, self.rows[:1], [], 1, 3)
        self.rows[0]["pair"] = [0, 0]
        with self.assertRaises(ValueError):
            audit(self.data, self.rows, [], 1, 3)
