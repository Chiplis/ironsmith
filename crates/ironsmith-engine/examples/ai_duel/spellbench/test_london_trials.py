import unittest

import numpy as np

from london_trials import evaluate, examples, requests


class LondonTrials(unittest.TestCase):
    def setUp(self):
        self.games = []
        for seed, bots in requests(100):
            seat = 1 - bots.index('v115-ui')
            redraw = bots[seat] == 'v115-redraw'
            counts = [1, 1]
            counts[seat] = int(redraw)
            hand = [0] * 32
            hand[3] = 1
            hand[8] = 1 - seat
            opening = dict(hand=hand, prior=bool(seat), special=None, seat=seat,
                           redraw=redraw, mulligans=counts)
            self.games.append(dict(seed=seed, bots=bots, pair=[8, 9], opening=opening,
                                   winner=int(redraw), error=None))

    def rows(self):
        return list(examples(100, [8, 9], self.games))

    def test_both_seats_and_decks(self):
        rows = self.rows()
        self.assertEqual([(y, d) for x, y, d in rows], [(-1, 8), (-1, 9), (1, 9), (1, 8)])
        self.assertEqual(rows[0][0], self.games[0]['opening']['hand'] + [1, 0, 0, 0])
        self.assertEqual(rows[2][0][-4:], [1, 1, 0, 0])

    def test_incomplete_pairs(self):
        self.games.pop()
        self.games[0]['error'] = 'aborted'
        self.games[2]['winner'] = None
        self.assertEqual(len(self.rows()), 1)

    def test_pair_guards(self):
        game = self.games[1]
        for obj, key, wrong in [(game, 'seed', 101), (game, 'pair', [9, 8]),
                                (game['opening'], 'hand', [0]*32),
                                (game['opening'], 'mulligans', [1, 0]),
                                (game['opening'], 'redraw', False)]:
            old = obj[key]
            obj[key] = wrong
            with self.subTest(key=key), self.assertRaises(ValueError):
                self.rows()
            obj[key] = old

    def test_margin_preserves_prior_and_sign(self):
        x, y, _ = zip(*self.rows())
        data = np.array(x), np.array(y), np.ones(4)
        coef = np.zeros(36)
        coef[32] = .125
        self.assertEqual(evaluate(data, coef, .125)['changes'], 0)
        self.assertEqual(evaluate(data, coef, 0)['lost'], 2)
        self.assertEqual(evaluate(data, -coef, 0)['lost'], 2)
        self.assertEqual(evaluate((data[0], -data[1], data[2]), coef, 0)['net'], 2)
