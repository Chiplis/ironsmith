import unittest
from report_duel_pairs import summary


class SeededPairTest(unittest.TestCase):
    def setUp(self):
        self.decks = [dict(name=s, style=s, format="legacy") for s in ["ramp", "combo"]]
        self.controls = [
            dict(pair=[0, 1], seed=k, seat=2, winner=1, error=None) for k in (8, 9)
        ]
        self.games = [
            dict(g, seat=p, winner=0 if g["seed"] == 9 and p == 0 else 1)
            for g in self.controls
            for p in (0, 1)
        ]

    def test_odd_deal_reverses_decks_but_not_seat_or_winner(self):
        r = summary(self.decks, self.controls, self.games)
        self.assertEqual(r["table"]["ramp"]["won"], 1)
        self.assertEqual(r["table"]["combo"]["won"], 2)
        self.assertEqual(r["flips"][0]["deck"], "combo")
        self.assertEqual(r["flips"][0]["seat"], 0)

    def test_must_use_exactly_one_pair_per_deal(self):
        for games in (
            self.games[1:],
            self.games + [self.games[0]],
            [*self.games[:-1], self.games[0]],
            [*self.games[:-1], dict(self.games[-1], winner=None)],
        ):
            with self.assertRaises(ValueError):
                summary(self.decks, self.controls, games)
