import unittest
from unittest.mock import patch
import copy
import jepa_symmetric as s


class TestOrder(unittest.TestCase):
    def test_exchangeable(self):
        for a in (-1, -0.011, -0.01, 0, 0.015, 0.016, 0.032, 0.064, 0.1, 1):
            for b in (-1, -0.011, -0.01, 0, 0.015, 0.016, 0.032, 0.064, 0.1, 1):
                self.assertEqual(s.verdict([a, b], 2), s.verdict([b, a], 2))
                if s.verdict([a], 1) is not None:
                    self.assertEqual(s.verdict([a, b], 2), "decline")
        self.assertEqual(s.verdict([0, 0.064], 2), "change")
        self.assertEqual(s.verdict([-0.01, 0.08], 2), "change")
        self.assertEqual(s.verdict([-0.011, 1], 2), "decline")
        self.assertEqual(s.verdict([0.032, 0.032], 2), "change")
        self.assertIsNone(s.verdict([0.015], 1))

    def test_failed(self):
        self.assertEqual(s.verdict([-0.02], 1), "veto")
        self.assertEqual(s.verdict([0], 4), "insufficient")
        self.assertEqual(s.verdict([], 4), "unavailable")
        self.assertEqual(s.verdict([], 1, "public count mismatch"), "unavailable")
        self.assertIsNone(s.verdict([], 1, "prefix invalidated"))
        for g, n in [([1.1], 1), ([float("nan")], 1), ([0], 0), ([], 5)]:
            with self.assertRaises(ValueError):
                s.verdict(g, n)

    @patch("jepa_symmetric.assess", side_effect=lambda arm, t, plan: t["v"])
    def test_missing_and_replay(self, _):
        def play(values):
            taps = iter(values)

            def fn(salt):
                val = next(taps)
                if val is None:
                    return dict(salt=salt, error="prefix invalidated")
                return dict(
                    salt=salt, traces={s.FIVE: dict(v=[0.25, val], work=[[1, 3]])}
                )

            return s.play("obs", [3, 6], None, fn)

        d = play([None, 0.25, None, 0.4])
        self.assertEqual((d["choice"], d["prompts"]), (6, 8))
        old = dict(
            observation="obs",
            choices=[3, 6],
            samples=d["samples"][:2],
            arms={s.FIVE: dict(status="weak", gaps=[0], attempts=2)},
        )
        with self.assertRaises(ValueError):
            s.reuse(old, None)
        s.verify_extra(old, d, None)
        for k in ("choice", "prompts", "gaps"):
            h = copy.deepcopy(d)
            h[k] = None
            with self.assertRaises(ValueError):
                s.verify_extra(old, h, None)
        for j in (0, 3):
            c = copy.deepcopy(d)
            c["samples"][j]["salt"] += 1
            with self.assertRaises(ValueError):
                s.verify_extra(old, c, None)
        self.assertEqual(play([None, None, None, None])["status"], "unavailable")
        self.assertEqual(play([0.25, None, None, None])["status"], "insufficient")
        self.assertEqual(play([0.21])["status"], "veto")
        self.assertEqual(play([0.251, 0.33])["status"], "change")

    def test_visible_only(self):
        for k in ("truth", "end", "winner", "seed", "sampled_opponent"):
            with self.assertRaises(ValueError):
                s.live(None, None, {k: 0}, 1, None)


if __name__ == "__main__":
    unittest.main()
