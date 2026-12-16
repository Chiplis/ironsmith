import unittest
import numpy as np
from jepa_opening_text_dev import decide, check_game
from jepa_opening_cards import Model, ARMS


class Stub:
    def encode(self, info, deck, opp):
        return {"roles": np.array([deck["a"]])}


class TestOpening(unittest.TestCase):
    def test_perspective(self):
        lists = [{"a": 35, "b": 25}, {"a": 20, "b": 40}]
        arms = Model(["a", "b"], np.eye(2), lists)
        info = {"actor": 1, "redraw": False, "hand": list("abaabaa")}
        heads = {
            k: np.zeros(arms.features([(info, lists[1])], k).shape[1]) for k in ARMS
        }
        self.assertTrue(
            all(
                v == 20
                for v in decide(arms, heads, Stub(), np.ones(1), info, lists).values()
            )
        )
        with self.assertRaises(ValueError):
            decide(arms, heads, Stub(), np.ones(1), dict(info, kept=[]), lists)

    def test_replay(self):
        end = dict(life=[20, 0], winner=0, turn=9)
        g = dict(seed=123, seat=0, prompts=25, end=end)
        d = dict(game=g, replay=dict(prompts=25, end=dict(end)))
        self.assertEqual(check_game(d, 123, 0), end)
        for seed, s in ((123, 1), (124, 0)):
            with self.assertRaises(ValueError):
                check_game(d, seed, s)
        d["replay"]["end"]["turn"] = 10
        with self.assertRaises(ValueError):
            check_game(d, 123, 0)
