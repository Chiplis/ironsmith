import unittest
import numpy as np

from test_jepa_stopping import fixture, rule
from jepa_stopping import STAGES, prepare, run_policy
from jepa_verification_policy import action, decide, learn, apply_policy, select
from jepa_verification_study import measured, threshold


class VerificationTest(unittest.TestCase):
    def test_actions(self):
        gaps = np.array([-0.4, 0.1, 0.2, 0.3, 0.01, 0.3])
        v = np.array(
            [[0.5, 1.0], [0.2, 1.0], [0.5, 1.0], [0.5, 1.0], [0.9, 1.0], [0.5, 1.0]]
        )
        more = np.array(
            [
                [0.0, 0.5, 0.0],
                [0.05, 0.5, 0.0],
                [0.2, 0.5, 0.5],
                [0.9, 0.1, 0.8],
                [0.0, 0.5, 0.2],
                [1.0, 0.5, 1.0],
            ]
        )
        active = np.ones(6, bool)
        active[-1] = False
        further, issue = action(gaps, active, v, more, 0.1, 0.15)
        np.testing.assert_array_equal(
            further, [False, False, False, True, False, False]
        )
        np.testing.assert_array_equal(issue, [False, False, True, False, False, True])
        self.assertFalse((issue & further).any())

    def test_reconstruct(self):
        d, e = fixture()
        eligible = np.ones(len(d["x"]), bool)
        p = prepare(d, eligible, eligible, e)
        p["check"] = p["work"][:, 3]
        p["budget"] = np.array([470, 470, 590, 590, 18])
        policy = learn(p)
        plan = policy["calibration"]
        hold = p["group"] % 4 == 0
        r = apply_policy(d, eligible, e, policy)
        cost = measured(p, r["request"], r["ask"])
        np.testing.assert_array_equal(cost[hold].sum(0), plan["work"][plan["selected"]])
        self.assertTrue((cost[hold].sum(0) <= 0.95 * p["budget"]).all())
        self.assertTrue((r["keep"] <= r["ask"]).all())
        self.assertTrue((r["ask"] <= (r["gap"] >= 0.016)).all())

    def test_reference(self):
        d, e = fixture()
        eligible = np.ones(len(d["x"]), bool)
        p = prepare(d, eligible, eligible, e)
        p["check"] = p["work"][:, 3]
        p["mask"] = p["group"] % 4 == 0
        p["budget"] = np.array([360, 360, 430, 430, 12])
        prev = run_policy(d, eligible, e, rule(d, e, 3))
        prev["ask"] = prev["gap"] >= 0.016
        result = threshold(p, prev)
        self.assertTrue((np.array(result["bill"]) <= 0.95 * p["budget"]).all())
        self.assertLessEqual(result["bill"][-1], 11)

    def test_partial(self):
        d, e = fixture(9)
        w = rule(d, e, 9)
        stages = {}
        for h in STAGES[:-1]:
            size = len(w["stages"][str(h)]["weights"])
            extra = np.zeros((size, 3))
            extra[0] = [1, 0, 0]
            stages[str(h)] = dict(more=extra, ask=np.zeros((size, 2)))
        cfg = dict(stages=stages, price=0.01, fee=0.02)
        for i in range(9):
            d["cost"][i, 0, i] = 161
        r = apply_policy(d, np.ones(9, bool), e, cfg)
        np.testing.assert_array_equal(r["used"], np.arange(9))
        np.testing.assert_array_equal(r["ask"], r["keep"])
        self.assertFalse(r["ask"][0])
        x = d["x"].copy()
        t = d["end"].copy()
        v, go, ask = decide(x, t, 1, e, cfg)
        x[:, :, 1:] = np.nan
        v2, go2, ask2 = decide(x, t, 1, e, cfg)
        np.testing.assert_array_equal(v, v2)
        np.testing.assert_array_equal(go, go2)
        np.testing.assert_array_equal(ask, ask2)

    def test_budget(self):
        bills = np.array(
            [
                [90, 1, 1, 1, 110],
                [90, 90, 90, 90, 90],
                [96, 1, 1, 1, 1],
                [95, 95, 95, 95, 95],
            ]
        )
        self.assertEqual(select(bills, np.array([8, 2, 9, 3]), np.full(5, 100)), 3)
        with self.assertRaises(ValueError):
            select(bills, np.ones(4), np.full(5, 25))


if __name__ == "__main__":
    unittest.main()
