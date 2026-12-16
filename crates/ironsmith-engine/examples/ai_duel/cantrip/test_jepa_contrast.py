"""Check paired training examples and the sampled-position comparison."""

from pathlib import Path
from unittest.mock import patch
import unittest
import os

if Path("v125-64.pt").exists():
    import numpy as np
    from jepa_card_data import EXAMPLE
    from jepa_leaf_pairs import select
    from jepa_contrast import (
        groups,
        fit,
        apply,
        choose,
        rate,
        transform,
        differences,
        Contrast,
    )


@unittest.skipUnless(Path("v125-64.pt").exists(), "requires prepared Cantrip archive")
class ContrastTests(unittest.TestCase):
    def test_same_horizon_same_deal_no_terminal_substitution(self):
        e = np.zeros(4, dtype=EXAMPLE)
        e["action"] = [2, 0, 3, 5]
        e["reference"] = [[4, 11], [3, 6], [1, -1], [-1, 8]]
        e["future"] = [[4, 12], [5, 8], [2, 9], [3, -1]]
        e["deal"] = [55, 56, 57, 58]
        e["winner"] = [1, 1, 0, 0]
        e["teacher"] = [0, 0, 1, 1]
        e["seat"] = [1, 1, 0, 1]
        d = select(e)
        np.testing.assert_array_equal(d["ids"], [[4, 4], [1, 2], [11, 12]])
        np.testing.assert_array_equal(d["outcome"], [1, -1, 1])
        np.testing.assert_array_equal(d["deal"], [55, 57, 55])
        np.testing.assert_array_equal(d["depth"], [1, 1, 3])
        np.testing.assert_array_equal(d["seat"], [1, 0, 1])

    def test_reversed_matchup_cannot_cross_split(self):
        plan = [dict(pair=[j, 100 + j], seeds=[j]) for j in range(16)]
        plan[12]["pair"] = plan[3]["pair"][::-1]
        with patch("jepa_contrast.jobs", return_value=plan):
            with self.assertRaisesRegex(ValueError, "matchup"):
                groups([1, 2], 1)
            self.assertEqual(groups([1, 2], 2)[12][1], groups([1, 2], 2)[3][1])

    def test_symmetric_differences_and_online_parity(self):
        rng = np.random.default_rng(71)
        x = rng.normal(size=(40, 2, 236))
        x[:10, :, 0:7] *= 50
        x[-1, 1] = x[-1, 0]
        w = rng.normal(size=244)
        b, d = differences(x)
        v = apply(b, d, w)
        np.testing.assert_allclose(v, -apply(b[:, ::-1], -d, w), atol=1e-12)
        for pair, expected in zip(x, v):
            online = rate(pair, w)
            self.assertTrue(np.all((online >= 0) & (online <= 1)))
            self.assertAlmostEqual(online[1] - online[0], expected, places=12)
        self.assertEqual(v[-1], 0)

    def test_grouped_fit_uses_only_paired_differences(self):
        rng = np.random.default_rng(11)
        base = np.full((60, 2), 0.5)
        d = np.zeros((60, 241))
        d[:, 7] = rng.normal(size=60)
        y = 0.05 * d[:, 7]
        g = np.repeat(np.arange(10), 6)
        w, _ = choose(base, d, y, g, "scores")
        self.assertLess(np.mean((apply(base, d, w) - y) ** 2), 0.05 * np.mean(y**2))
        np.testing.assert_allclose(fit(d, y, "scores"), fit(-d, -y, "scores"))
        with self.assertRaisesRegex(ValueError, "matchups"):
            choose(base, d, y, g % 3, "scores")

    def test_terminal_mixed_and_wrong_perspective(self):
        class Fake:
            def encode(self, raw, seat):
                return np.stack([np.full(236, x[0]) for x in raw])

        c = Contrast.__new__(Contrast)
        c.encoder = Fake()
        c.weights = np.ones(244)
        a, b = ({"actor": 1, "x": x} for x in ("01", "02"))
        result = c.values([a, {"winner": 1}, b, {"winner": 0}, {"winner": None}], 1)
        np.testing.assert_array_equal(result[[1, 3, 4]], [1, 0, 0.5])
        anchor = c.values([{"winner": 0}, a, b], 1)
        np.testing.assert_allclose(
            anchor[1:], transform(c.encoder.encode([b"\x01", b"\x02"], 1))[0]
        )
        with self.assertRaises(ValueError):
            c.values([a], 0)
        with self.assertRaises(ValueError):
            c.values([dict(a, truth=[])], 1)
        with self.assertRaises(ValueError):
            c.values([{"error": "no sample"}], 1)

    def test_no_card_control_excludes_logits_and_latents(self):
        rng = np.random.default_rng(19)
        dx = rng.normal(size=(120, 245))
        y = rng.normal(size=120)
        before = fit(dx, y, "no_card")
        dx[:, [7, 15]] *= -9
        dx[:, 240:] *= -10
        np.testing.assert_array_equal(before, fit(dx, y, "no_card"))
        np.testing.assert_array_equal(before[[7, 15]], 0)
        np.testing.assert_array_equal(before[240:], 0)

    @unittest.skipUnless(os.getenv("JEPA_LEAF_RUN"), "requires the paired training run")
    def test_frozen_pairs_match_serving(self):
        import torch
        from jepa_card_train import load
        from jepa_turn import TurnPlanner

        torch.set_num_threads(1)
        root = Path(os.environ["JEPA_LEAF_RUN"])
        planner = TurnPlanner(
            root,
            dict(
                profile="guide",
                value="mix",
                transformer="cards-medium-8",
                card_mode="leaf",
                contrast="contrast-34",
            ),
        )
        source = load(root / "card-data-0" / "024.npz")
        data = select(source["examples"])
        with np.load(root / "leaf-pairs-34" / "024.npz", allow_pickle=False) as archive:
            base, dx = differences(archive["x"])
        expected = apply(base, dx, planner.rater.weights)
        for i in range(12):
            seat = int(data["seat"][i])
            states = []
            for j in data["ids"][i]:
                lo, hi = source["offsets"][j : j + 2]
                states.append(dict(x=source["blob"][lo:hi].tobytes().hex(), actor=seat))
            v = planner.rater.values(states, seat)
            self.assertAlmostEqual(v[1] - v[0], expected[i], delta=1e-5)
        with self.assertRaisesRegex(ValueError, "wrong frozen encoders"):
            Contrast(root, "contrast-34", "cards-small-8")


if __name__ == "__main__":
    unittest.main()
