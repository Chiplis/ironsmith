"""Check that paired outcome models cannot read live hidden information."""

import os
from pathlib import Path
import unittest
from unittest.mock import Mock

if Path("v125-64.pt").exists():
    import numpy as np
    from jepa_reversal import Reversal, features, fit, predict, evaluate
    from jepa_views import matched
    from jepa_worlds import read


@unittest.skipUnless(Path("v125-64.pt").exists(), "requires prepared Cantrip archive")
class ReversalTests(unittest.TestCase):
    def setUp(self):
        self.x = np.random.default_rng(39).normal(size=(100, 2, 18))
        self.x[1, 0] = self.x[1, 1]
        self.y = np.zeros(100)
        self.y[::5] = 1
        self.y[2::5] = -1
        self.weights = fit(self.x, self.y)

    def test_swap_invariance(self):
        x = self.x.copy()
        x[2:8] *= 30
        g, r, p = predict(x, self.weights)
        rev = predict(x[:, ::-1], self.weights)[2]
        np.testing.assert_allclose(p, -rev, atol=1e-12)
        self.assertEqual(p[1], 0)
        self.assertTrue(np.all((g[:, 0] + p >= 0) & (g[:, 0] + p <= 1)))
        for old, new in zip(self.weights, fit(self.x[:, ::-1], -self.y)):
            np.testing.assert_allclose(old, new, atol=1e-12)

    def test_common_data_does_not_change_direction(self):
        # Pairs with the same result can teach risk, never preference.
        x = self.x.copy()
        x[self.y == 0] *= 0.001
        risk, direction = fit(x, self.y)
        np.testing.assert_allclose(direction, self.weights[1])
        self.assertGreater(np.linalg.norm(self.weights[0] - risk), 0.01)
        with self.assertRaises(ValueError):
            fit(x, np.zeros(len(x)))
        x[0, 0, 0] = np.nan
        with self.assertRaises(ValueError):
            features(x)

    def test_matched_views_are_from_same_line(self):
        game = dict(
            seed=71,
            end=dict(winner=0),
            turns=[dict(turn=3, x=["01", "02"]), dict(turn=5, x=["03", "04"])],
            branches=[
                dict(
                    turn=2,
                    seat=1,
                    end=dict(winner=1),
                    turns=[dict(turn=3, x=["05", "06"]), dict(turn=4, x=["07", "08"])],
                ),
                dict(end=dict(error="engine failure")),
            ],
        )
        self.assertEqual(
            list(matched(game)),
            [(71, 2, 1, 1, [0, 1], [bytes([n]) for n in (2, 1, 6, 5)])],
        )
        game["end"] = dict(error="engine failure")
        self.assertEqual(list(matched(game)), [])

    def test_only_paired_simulations_and_exact_terminals(self):
        model = Reversal.__new__(Reversal)
        model.weights = self.weights
        model.views = Mock()
        model.views.encode.return_value = self.x[0]
        other = dict(actor=0, turn=4, x="10")
        a = dict(actor=1, turn=4, x="11", sampled_opponent=other)
        b = dict(a, x="12")
        for bad in [
            dict(a, node=0),
            dict(a, truth=[]),
            dict(a, actor=0),
            dict(a, error="x"),
            dict(a, sampled_opponent={}),
            dict(a, sampled_opponent=dict(other, truth=[])),
            dict(a, sampled_opponent=dict(other, turn=3)),
        ]:
            with self.assertRaises(ValueError):
                model.values([bad, b], 1)
        model.views.encode.assert_not_called()
        wrong = dict(b, turn=5, sampled_opponent=dict(other, turn=5))
        with self.assertRaisesRegex(ValueError, "boundaries"):
            model.values([a, wrong], 1)
        g, _, v = predict(self.x[:1], self.weights)
        got = model.values([a, dict(winner=0), b, dict(winner=1), dict(winner=None)], 1)
        np.testing.assert_allclose(got, [g[0, 0], 0, g[0, 0] + v[0], 1, 0.5])
        np.testing.assert_allclose(model.values([dict(winner=1), a, b], 1), [1, *g[0]])

    def test_measures_new_rescues_and_price(self):
        y = np.array([1, 1, -1, -1, 0.0])
        a = np.array([0.2, 0, 0.1, 0, 0.8])
        b = np.array([0, 0.2, 0.1, 0.3, 0])
        results = evaluate(y, a, b, np.array([0, 0, 1, 1, 2]))
        self.assertEqual(results["recommended"], 3)
        self.assertEqual(results["rescued"], 1)
        self.assertEqual(results["lost"], 1)
        self.assertEqual(results["net_vs_guide"], 1)

    @unittest.skipUnless(
        os.environ.get("JEPA_REVERSAL_RUN"), "optional trained evaluator"
    )
    def test_native_sampling_and_matched_control(self):
        from jepa_campaign import games
        from jepa_match import Watch
        from jepa_turn import TurnPlanner
        from jepa_worlds import Host, MODE

        root = Path(os.environ["JEPA_REVERSAL_RUN"])
        g = games("development")[0]
        native = Host(g["file"], g["pair"], "115", MODE, actor=root / "actor-rounds")
        try:
            host = Watch(native, segments=True)
            row = host.ask("start", g["seed"], 2)
            seat = row["actor"]
            menu = bytes.fromhex(row["x"][:12])[4]
            self.assertGreaterEqual(menu, 2)
            moves = [row["base"], int(row["base"] == 0)]
            states = host.ask("opposed", 82, moves, 1, {})
            direct = host.ask("conditioned", 82, moves, 1, {})
            self.assertEqual(len(states), 2)
            cfg = dict(profile="resources", condition=True, segments=True)
            rates = {}
            for name in ("mix", "views-guide", "views-opposed", "reversal"):
                planner = TurnPlanner(root, dict(cfg, value=name))
                if name != "mix":
                    self.assertEqual(planner.new(seat).sample, "opposed")
                batch = direct if name == "mix" else states
                rates[name] = planner.rater.values(batch, seat)
            np.testing.assert_allclose(rates["mix"], rates["views-guide"], atol=1e-6)
            from jepa_dual import DualRater

            direct_dual = DualRater(root / "dual.pt").values(states, seat)
            np.testing.assert_allclose(rates["views-opposed"], direct_dual, atol=1e-6)
            self.assertAlmostEqual(rates["mix"][0], rates["reversal"][0], places=5)
            with self.assertRaises(ValueError):
                planner.rater.values(direct, seat)
        finally:
            native.close()

    @unittest.skipUnless(
        os.environ.get("JEPA_REVERSAL_RUN"), "optional trained evaluator"
    )
    def test_archived_pair_matches_serving(self):
        root = Path(os.environ["JEPA_REVERSAL_RUN"])
        model = Reversal(root, root / "reversal-38" / "reversal.json")
        with np.load(root / "views-38" / "000.npz", allow_pickle=False) as file:
            archive = file["x"]
        game = next(
            g for g in read(root / "card-games-0" / "0000.json.gz") if list(matched(g))
        )
        seed, t, s, d, _, raw = next(matched(game))
        states = [
            dict(
                turn=t + d,
                actor=s,
                x=raw[i].hex(),
                sampled_opponent=dict(turn=t + d, actor=1 - s, x=raw[i + 1].hex()),
            )
            for i in (0, 2)
        ]
        actual = model.values(states, s)
        g, _, v = predict(archive[:1], model.weights)
        np.testing.assert_allclose(actual, [g[0, 0], g[0, 0] + v[0]], atol=1e-6)
        with self.assertRaisesRegex(ValueError, "perspective"):
            model.values([dict(states[0], x=raw[1].hex())], s)


if __name__ == "__main__":
    unittest.main()
