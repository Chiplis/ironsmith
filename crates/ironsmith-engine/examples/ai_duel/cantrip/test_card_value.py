import unittest

import numpy as np

from train_card_value import FORMATS, build, card_counts, metrics, optimize, parameters, projection, vocabulary


class CardValueTests(unittest.TestCase):
    def setUp(self):
        self.base = [[0.]*29, {}]
        self.names = ['A', 'B', 'C', 'D']
        self.records = []
        for i, fmt in enumerate(FORMATS):
            for j in (0, 1):
                cards = dict(terms=[1.]+[0.]*28, field=[['A' if j else 'B'], []],
                             hand=['C'], prior=.5)
                g = dict(pair=[2*i, 2*i+1], seed=i*4+2*j, winner=1-j,
                         samples=[dict(turn=1, seat=0, y=j)], cards=[cards])
                self.records.append((fmt, g))

    def test_zone_signs_and_duplicates(self):
        row = dict(field=[['A', 'A'], ['A', 'B']], hand=['B', 'B'])
        self.assertEqual(card_counts(row), {('A',0):1, ('B',0):-1, ('B',1):2})

    def test_training_transfer_and_validation(self):
        data = build(self.records, self.names, self.base)
        self.assertEqual((data.info['matched'], data.info['observed_cards']), (6, 3))
        texts = {k: 'creature magic' for k in self.names}
        t = projection(self.names, texts, vocabulary(texts), 1.)
        base = parameters(self.base, self.names)
        trained = optimize(data, t, base, 1., 1.)
        self.assertGreater(trained[29], trained[31])
        self.assertAlmostEqual(trained[35], 0.)
        self.assertLess(metrics(data, trained)['loss'], metrics(data, base)['loss'])
        self.assertEqual(metrics(data, trained)['matched_accuracy'], 1.)

    def test_check_native_probabilities(self):
        self.records[0][1]['cards'][0]['prior'] = .9
        with self.assertRaisesRegex(ValueError, 'native'):
            build(self.records, self.names, self.base)

    def test_reject_reversed_winner(self):
        self.records[0][1]['winner'] = 0
        with self.assertRaisesRegex(ValueError, 'target'):
            build(self.records, self.names, self.base)

    def test_require_all_formats(self):
        with self.assertRaisesRegex(ValueError, 'format'):
            build(self.records[2:], self.names, self.base)
