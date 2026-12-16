import random, unittest
import numpy as np
from jepa_symmetric_report import preferences, paired_interval, summarize, independent


class Reports(unittest.TestCase):
    def test_weak_can_pass(self):
        v = preferences([0, 0.064])
        self.assertEqual(
            v, dict(original=False, symmetric=True, first=False, strict=False)
        )
        self.assertEqual(
            preferences([0.064, 0]),
            dict(original=True, symmetric=True, first=True, strict=False),
        )
        self.assertTrue(all(preferences([0.032, 0.032]).values()))
        self.assertFalse(any(preferences([]).values()))
        self.assertFalse(preferences([-0.011, 0.15])["symmetric"])

    def test_whole_clusters(self):
        x = np.array([1, -1, 0])
        self.assertEqual(paired_interval(x, [9, 9, 3], 9713), [0.0, 0.0])
        lo, hi = paired_interval(x, [9, 7, 3], 9714)
        self.assertLess(lo, 0)
        self.assertGreater(hi, 0)
        self.assertEqual(
            summarize(np.ones(4, int), np.array([1, 1, -1, 0]), np.array([4, 4, 5, 6])),
            dict(rescues=2, harms=1, net=1, rescued_deals=1, harmed_deals=1),
        )

    def test_score_reconstruction(self):
        rng = random.Random("turn-v1:abc")

        def event(v):
            return dict(
                salt=rng.getrandbits(56),
                traces={
                    "static-5": dict(
                        x=[[[0.5] * 3], [[v] * 3]],
                        end=[[False], [False]],
                        work=[[1, 2]],
                    )
                },
            )

        rec = dict(
            observation="abc",
            samples=[event(0.5), event(0.625)],
            gaps=[0, 0.125],
            choice=3,
            choices=[5, 3],
            prompts=6,
            status="change",
        )
        self.assertEqual(independent(rec, []), [0, 0.125])
        for k, v in (
            ("prompts", 4),
            ("samples", rec["samples"][::-1]),
            ("gaps", [0, 0.08]),
            ("choice", 5),
        ):
            with self.assertRaises(ValueError):
                independent({**rec, k: v}, [])


if __name__ == "__main__":
    unittest.main()
