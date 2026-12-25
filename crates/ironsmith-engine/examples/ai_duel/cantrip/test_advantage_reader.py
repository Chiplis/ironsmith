import unittest
import numpy as np
import torch

from train_advantage_reader import pack, evaluate, objective, ranking_loss


class AdvantageTests(unittest.TestCase):
    def setUp(self):
        self.rows = [
            dict(x=np.array([[1], [0], [5]], dtype='f'), scores={1: .5, 0: .6}, base=1, pick=1),
            dict(x=np.array([[0], [3], [1]], dtype='f'), scores={0: .6, 1: .4, 2: .7}, base=0, pick=1),
        ]

    def test_actions_are_matched_within_menu_and_unscored_moves_excluded(self):
        _, pairs, gaps, weights = pack(self.rows)
        self.assertEqual(pairs.tolist(), [[1, 0], [3, 4], [3, 5]])
        torch.testing.assert_close(gaps, torch.tensor([.1, -.2, .1]))
        self.assertEqual(weights.tolist(), [1., .5, .5])

    def test_validation_tracks_unscored_proposals_and_skips_overrides(self):
        result = evaluate(lambda x: x[:, 0], self.rows, fallback=True)
        self.assertEqual(result['menus'], 1)
        self.assertEqual(result['thresholds']['0.6']['unscored'], 1)
        self.assertEqual(result['thresholds']['0.6']['changes'], 0)

    def test_both_losses_prefer_correct_sign(self):
        _, _, gaps, weights = pack(self.rows)
        for loss in (objective, ranking_loss):
            self.assertLess(loss(gaps, gaps, weights), loss(-gaps, gaps, weights))


if __name__ == '__main__':
    unittest.main()
