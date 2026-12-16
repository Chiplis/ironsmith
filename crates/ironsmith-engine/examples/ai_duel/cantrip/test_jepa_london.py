import unittest
import numpy as np
from jepa_london import ARMS, Opening, fit, train, CUTOFF
from jepa_london_data import pairwise
from jepa_london_study import evaluate, compare


class OpeningTest(unittest.TestCase):
    def setUp(self):
        self.encoder = Opening(
            {
                "Hill": "Type: Basic Land — Mountain",
                "Dog": "Mana cost: {R}\nType: Creature — Dog\nHaste",
                "Rock": "Mana cost: {2}\nType: Artifact",
            }
        )
        self.info = dict(actor=0, redraw=False, hand=["Hill"] * 3 + ["Dog"] * 4)
        self.own = dict(Hill=24, Dog=15, Rock=21)
        self.foe = dict(Hill=24, Dog=30, Rock=6)

    def encode(self, **kwargs):
        return self.encoder.encode(dict(self.info, **kwargs), self.own, self.foe)

    def test_menu(self):
        x = self.encode()
        for k in ARMS:
            np.testing.assert_array_equal(
                x[k], self.encode(hand=self.info["hand"][::-1])[k]
            )
            self.assertFalse(self.encode(redraw=True)[k].any())
        self.assertEqual(x["keep"][0], 1.0)
        for field in [
            "seed",
            "winner",
            "kept",
            "end",
            "pair",
            "future",
            "opponent_hand",
        ]:
            with self.assertRaises(ValueError):
                self.encode(**{field: 0})
        with self.assertRaises(ValueError):
            self.encode(hand=["Hill"] * 6)
        with self.assertRaises(ValueError):
            self.encode(hand=["Missing"] * 7)

    def test_enemy(self):
        x = self.encode()
        y = self.encoder.encode(self.info, self.own, self.own)
        np.testing.assert_array_equal(x["roles"], y["roles"])
        self.assertTrue(np.any(x["match"] != y["match"]))

    def test_redraw_only(self):
        for w in [CUTOFF - 0.001, CUTOFF, CUTOFF + 0.001, 2.0]:
            for redraw in [False, True]:
                r = self.encoder.decide(
                    dict(self.info, redraw=redraw),
                    self.own,
                    self.foe,
                    dict(arm="keep", weights=[w]),
                )
                self.assertEqual(r["redraw"], redraw or w < CUTOFF)

    def test_symmetry(self):
        rng = np.random.default_rng(82)
        x = rng.normal(size=(70, 8))
        y = np.sign(x[:, 1])
        w = fit(x, y, 3.0)
        self.assertGreater(w[1], 0.0)
        np.testing.assert_allclose(w, fit(-x, -y, 3.0))
        np.testing.assert_allclose(-w, fit(x, -y, 3.0))
        groups = np.arange(70) // 4
        out = train(x, y, groups, "match")
        self.assertEqual(len(out["weights"]), 8)
        self.assertTrue(np.isfinite(out["cv"]).all())

    def test_group_uncertainty(self):
        r = compare(np.ones(3), np.array([0, 0, 1]), [0, 1])
        np.testing.assert_array_equal(r["interval95"], [1, 1])

    def test_pairing(self):
        keep = self.encode()
        discard = self.encode(redraw=True)
        rows = [
            dict(seed=i, fold=2, winner=y, x=[keep, discard] if y else [keep, keep])
            for i, y in enumerate([1, 1, 0])
        ]
        d = pairwise({(7, 1, 2): rows}, {7: 2})
        np.testing.assert_array_equal(d["keep"], [[1.0], [1.0]])
        games = dict(
            seed=np.arange(3),
            order=np.asarray([[1, 2]] * 3),
            winner=np.array([1, 1, 0]),
            **{k: np.array([[x[k] for x in r["x"]] for r in rows]) for k in ARMS}
        )
        heads = {k: dict(weights=[1.0] + [0.0] * (len(keep[k]) - 1)) for k in ARMS}
        scores = evaluate(d, games, {7: 2}, heads)
        for k in ARMS:
            self.assertEqual(scores[k]["vs_keep"]["delta"], 0)
            self.assertAlmostEqual(
                scores[k]["log_loss"], (np.log(2) + np.logaddexp(0, -1)) / 2
            )
        rows[0]["fold"] = 0
        with self.assertRaises(ValueError):
            pairwise({(7, 1, 2): rows}, {7: 2})
