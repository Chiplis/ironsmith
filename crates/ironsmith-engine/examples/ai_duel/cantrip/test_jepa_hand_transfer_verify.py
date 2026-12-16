import unittest
import numpy as np
from jepa_hand_transfer_verify import integrate, verify
from jepa_hand_sampler import exact


class TestIntegral(unittest.TestCase):
    def test_single(self):
        odds = np.array([0.000001, 0.1, 1.0, 30.0, 400.0])
        sel = np.stack((odds, np.zeros_like(odds)), 1)
        got = integrate(sel, np.ones(len(sel)))
        np.testing.assert_allclose(
            got, np.log(odds / (1 + odds)), atol=1e-11, rtol=1e-11
        )

    def test_extreme(self):
        rng = np.random.default_rng(27)
        chosen = np.exp(rng.uniform(np.log(0.051), np.log(19.99), (270, 9)))
        chosen[(np.arange(9)[None, :] > (np.arange(270) % 9)[:, None])] = 0.0
        other = np.exp(rng.uniform(np.log(0.051), np.log(2500), 270))
        np.testing.assert_allclose(
            integrate(chosen, other),
            np.log(exact(chosen, other)),
            atol=1e-11,
            rtol=1e-11,
        )

    def test_original_disagreement(self):
        data = dict(
            a=np.array([[19.0, 0.0], [0.5, 0.5]]),
            a_remaining=np.array([0.06, 10]),
            mult=np.zeros(2),
        )
        ll, err, previous = verify(data, "a")
        self.assertLess(err, 1e-10)
        self.assertEqual(previous["failed_rows"], [0])
        self.assertAlmostEqual(np.exp(ll[0]), 19 / 19.06)

    def test_bad_rates(self):
        for v in (0.0, -1.0, np.nan):
            with self.assertRaises(ValueError):
                integrate(np.array([[v]]), np.array([1.0]))


if __name__ == "__main__":
    unittest.main()
