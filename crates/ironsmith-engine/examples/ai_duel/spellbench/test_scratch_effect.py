import unittest
import torch
import numpy as np
from scratch import Actor
from scratch_effect import features, Improved, fit, oriented
from scratch_pairs import category, outcome


class EffectTests(unittest.TestCase):
    def test_bucket(self):
        from scratch import length_bucket

        def sample(n):
            return ((np.zeros((n, 4)), None, 0, 0, 2), 0, 0, 0, 0, 0, 0)

        self.assertEqual(
            [length_bucket(sample(i)) for i in [7, 8, 9, 16, 17, 32]],
            [0, 0, 1, 1, 2, 3],
        )

    def test_orientation(self):
        self.assertEqual(oriented(dict(outcomes=[-1, 1])), 1)
        self.assertEqual(oriented(dict(outcomes=[1, -1])), -1)
        self.assertEqual(oriented(dict(outcomes=[1, 1])), 0)
        self.assertEqual(outcome(dict(error=None, winner=0), 1), -1)
        self.assertEqual(outcome(dict(error=None, winner=0), 0), 1)

    def test_actions(self):
        for codes, kind in [([16, 15], "open"), ([18, 17], "block"), ([0, 2], None)]:
            actions = [[[1, 0], np.eye(48)[i].tolist()] for i in codes]
            self.assertEqual(category(dict(actions=actions, cards=[])), kind)

    def test_fit(self):
        x = np.array([[1.0], [-1.0], [99.0]])
        y = np.array([1.0, -1.0, 0.0])
        w = fit(x, y, 1.0)
        self.assertGreater(w[1], 0)
        np.testing.assert_allclose(w, fit(x[:2], y[:2], 1.0))

    def test_isolation(self):
        ids = torch.zeros(3, 8, 4, dtype=torch.long)
        ids[:, :, 0] = torch.tensor([8, 2, 2, 6, 6, 0, 0, 0])
        ids[:, 3:5, 2] = 1
        ids[1, 4, 3] = 2
        x = torch.zeros(3, 8, 64)
        x[:, 1, 26] = 1
        x[:, 2, 27] = 1
        x[:, 1:3, 35] = 1
        x[:, 1:3, 42:44] = 0.3
        for i, (a, b) in enumerate([(16, 15), (18, 17), (0, 2)]):
            x[i, 3, a] = x[i, 4, b] = 1
        f, yes, block = features(ids, x)
        self.assertEqual(yes.sum(1).tolist(), [1, 1, 0])
        self.assertEqual(block[:, 0].tolist(), [False, True, False])
        model = Improved(f.size(1))
        model.effect.weight.data[:, 0] = torch.tensor([-3.0, 4.0])
        phase = torch.zeros(3, dtype=torch.long)
        y, v = model(ids, x, phase)
        orig, prior = Actor.forward(model, ids, x, phase)
        torch.testing.assert_close(y[2], orig[2])
        torch.testing.assert_close(v, prior)
        self.assertEqual(y[:2].argmax(1).tolist(), [3, 4])
        self.assertTrue((y[ids[:, :, 0] != 6] < -1e8).all())


if __name__ == "__main__":
    torch.set_num_threads(1)
    unittest.main()
