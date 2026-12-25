"""Verify reader serialization and the pilot's reserved search slot."""
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import numpy as np
import torch

from refit_reader import alternatives, evaluate, read, top_two_loss
from train_reader import Reader, write


class ReaderTests(unittest.TestCase):
    def test_round_trip(self):
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / 'reader.bin'
            model = Reader(224)
            write(path, model, 224)
            for a, b in zip(model.parameters(), read(path).parameters(), strict=True):
                self.assertTrue(torch.equal(a, b))
            path.write_bytes(path.read_bytes() + b'x')
            with self.assertRaisesRegex(ValueError, 'size'):
                read(path)

    def test_tied_scores_have_no_preferred_alternative(self):
        row = dict(x=np.ones((4, 1), dtype='f'), mask=np.ones(4, dtype='f'),
                   weight=1., base=3, target=np.array([.5, .5, 0, 0], dtype='f'))
        self.assertEqual(evaluate(lambda x: x[:, 0], [row])['proposal_opportunities'], 0)
        with self.assertRaisesRegex(ValueError, 'no ranked alternatives'):
            alternatives([row])

    def test_pilot_never_consumes_proposal_slot(self):
        row = dict(x=np.array([[10], [3], [2], [1]], dtype='f'),
                   mask=np.ones(4, dtype='f'), weight=1., base=0,
                   target=np.array([.2, 0, .8, 0], dtype='f'))
        def scores(x):
            return x[:, 0]

        examples = alternatives([row])
        self.assertEqual(examples[0]['target'].tolist(), [0, 0, 1, 0])
        self.assertEqual(evaluate(scores, [row])['proposals_correct'], 1)
        self.assertAlmostEqual(float(top_two_loss(scores, examples)), np.log1p(np.exp(-1)))
        row['x'][3] = 4
        self.assertEqual(evaluate(scores, [row])['proposals_correct'], 0)


if __name__ == '__main__':
    unittest.main()
