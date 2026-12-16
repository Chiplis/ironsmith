"""Guards for reward isolation, calibration, partial rollouts and shared menu depth."""

import unittest
import numpy as np
from jepa_stopping import (
    STAGES,
    choose_depth,
    pools,
    observe,
    values,
    learn,
    prepare,
    run_policy,
)


def fixture(n=200):
    rng = np.random.default_rng(7001)

    def cfg(h):
        return dict(weights=rng.standard_normal((h, 3)), adaptive=False, depth=h)

    x = rng.random((n, 2, 9, 3))
    t = np.zeros(x.shape[:3], bool)
    d = dict(x=x, end=t, cost=np.ones(t.shape, int), group=np.arange(n) // 5)
    return d, pools(cfg(3), cfg(5), cfg(9))


def rule(d, m, stop):
    n = observe(d["x"], d["end"], 1, m)[1].shape[2]
    stages = {}
    for h in STAGES[:-1]:
        w = np.zeros((n, 2))
        w[0] = [float(h < stop), 1.0]
        stages[str(h)] = dict(weights=w.tolist())
    return dict(stages=stages, price=0.1, minimum=0.01)


class StopTest(unittest.TestCase):
    def test_prefix_only(self):
        d, m = fixture()
        for h in STAGES:
            x = d["x"].copy()
            t = d["end"].copy()
            a = choose_depth(x, t, h, m, rule(d, m, 5))
            x[:, :, h:] = np.nan
            t[:, :, h:] = True
            b = choose_depth(x, t, h, m, rule(d, m, 5))
            for left, right in zip(a, b):
                np.testing.assert_array_equal(left, right)

    def test_all_depths_and_bill(self):
        d, m = fixture()
        active = np.arange(len(d["x"])) % 4 != 1
        for h in STAGES:
            r = run_policy(d, active, m, rule(d, m, h))
            self.assertTrue((r["request"] == h * active).all())
            self.assertTrue((r["cost"] == 2 * h * active[:, None]).all())
            v = values(d["x"], d["end"], h, m)
            np.testing.assert_allclose(r["gap"], active * (v[:, 1] - v[:, 0]))

    def test_cap_fallback(self):
        d, m = fixture(10)
        for i in range(9):
            d["cost"][i, 1, i] = 161
        r = run_policy(d, np.ones(10, bool), m, rule(d, m, 9))
        self.assertEqual(r["request"].tolist(), [1, 2, 3, 5, 5, 7, 7, 9, 9, 9])
        self.assertEqual(r["used"].tolist(), list(range(10)))
        self.assertFalse(r["keep"][0])
        for i in range(1, 10):
            v = values(d["x"], d["end"], i, m)[i]
            self.assertAlmostEqual(r["gap"][i], v[1] - v[0])

    def test_dead_branches(self):
        d, m = fixture(4)
        d["end"][:2, 0] = True
        d["x"][:2, 0] = 1
        d["end"][2:, 1] = True
        d["x"][2:, 1] = 0
        d["cost"][:, :, 1:] = np.where(d["end"][:, :, 1:], 0, 1)
        r = run_policy(d, np.ones(4, bool), m, rule(d, m, 9))
        self.assertTrue((r["request"] == 1).all())
        self.assertFalse(r["keep"].any())

    def test_no_calibration_feedback(self):
        d, m = fixture()
        allowed = np.ones(len(d["x"]), bool)
        p = prepare(d, allowed, allowed, m)
        y = np.sign(p["gaps"][:, -1])
        v = learn(p, y)
        y[d["group"] % 4 == 0] *= -1
        self.assertEqual(v, learn(p, y))
        held = d["group"] % 4 == 0
        bill = run_policy(d, held, m, v)["cost"].sum(0)
        np.testing.assert_array_equal(bill, v["calibration"]["used"])
        self.assertTrue((bill <= 0.95 * np.array(v["calibration"]["reference"])).all())

    def test_menu_order(self):
        d, m = fixture()
        q = rule(d, m, 5)
        x = d["x"].reshape(-1, 4, 9, 3)
        t = d["end"].reshape(-1, 4, 9)
        x[:, 1] = 0
        t[:, 1] = True
        for h in STAGES:
            v, moves = choose_depth(x, t, h, m, q)
            u, other = choose_depth(x[:, [0, 3, 2, 1]], t[:, [0, 3, 2, 1]], h, m, q)
            np.testing.assert_allclose(v, u[:, [0, 3, 2, 1]])
            np.testing.assert_array_equal(moves, other)
            self.assertTrue((moves == (h < 5)).all())

    def test_disallow_bad_model(self):
        d, m = fixture()
        q = rule(d, m, 9)
        q["stages"]["1"]["weights"][0][1] = float("nan")
        with self.assertRaises(ValueError):
            choose_depth(d["x"], d["end"], 1, m, q)
        with self.assertRaises(ValueError):
            observe(d["x"], d["end"], 6, m)


if __name__ == "__main__":
    unittest.main()
