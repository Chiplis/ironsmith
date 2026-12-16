import unittest
from redraw_value import check_features, collect, fit, value
from constructed_openings import evaluate, tally
from collections import Counter


def features(seat):
    x = [0] * 32
    x[1] = 1
    x[8] = x[9] = 1 - seat
    return x


def trial():
    x = features(0)
    screen = [dict(seed=k, seat=0, features=x, redraw=[False, True]) for k in (4, 6)]
    gs = [
        dict(
            seed=4,
            seat=v,
            winner=w,
            events=[dict(mulligans=int(v == 0)), {}],
            error=None,
            probe=0,
            pair=[0, 1],
        )
        for v, w in [(2, 1), (0, 0)]
    ]
    return screen, gs, [0, 1], [[4, 0, 0], [6, 0, 0]]


class TrainingTest(unittest.TestCase):
    def test_first_disagreement_uses_per_seat_sampling_weight(self):
        s, g, p, r = trial()
        self.assertEqual(collect(s, g, p, r), [(features(0), 1, 2)])
        g[1]["winner"] = 1
        self.assertEqual(collect(s, g, p, r), [(features(0), 0, 2)])
        g[0]["winner"] = 0
        self.assertEqual(collect(s, g, p, r), [(features(0), -1, 2)])

    def test_corrupt_pair_rejected(self):
        for k, v in [
            ("error", "missing"),
            ("winner", None),
            ("seed", 6),
            ("pair", [1, 0]),
            ("events", [{"mulligans": 1}, {"mulligans": 1}]),
        ]:
            s, g, p, r = trial()
            g[1][k] = v
            with self.assertRaises(ValueError):
                collect(s, g, p, r)
        s, g, p, r = trial()
        s[0]["next_card"] = "unseen"
        with self.assertRaises(ValueError):
            collect(s, g, p, r)

    def test_bad_observations(self):
        for x in [features(1), [0] * 32, [1] * 32, [8] + [0] * 31]:
            with self.assertRaises(ValueError):
                check_features(x, 0)

    def test_paired_head_learns_both_signs_and_ignores_ties(self):
        a, b = features(0), features(1)
        h = fit([(a, 1, 1), (b, -1, 1)] * 8)
        self.assertGreater(value(h, a), 0)
        self.assertLess(value(h, b), 0)
        self.assertEqual(value(fit([(a, 0, 2)]), a), 0)
        with self.assertRaises(ValueError):
            fit([])

    def test_seat_pair_has_one_sample_per_seat(self):
        c = [Counter(), Counter()]
        with self.assertRaises(ValueError):
            tally(c, [True, False], 2, False)
        tally(c, [True, False], 2, True)
        tally(c, [True, True], 3, True)
        self.assertEqual(c, [{2: 1, 3: 1}, {3: 1}])

    def test_opening_probe_needs_unique_checkpoints(self):
        for versions in [[], [83, 83], [83, "v83"], [0]]:
            with self.assertRaises(ValueError):
                evaluate(None, "legacy", versions=versions)
