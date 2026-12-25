import unittest

import numpy as np
from scipy.special import logit

from train_blend import contexts, design, rotation


class BlendTests(unittest.TestCase):
    def test_deal_rotation_boundaries(self):
        for i in range(2):
            for seed in (100+i*12, 111+i*12):
                self.assertEqual(rotation({'seed':seed}, 100, 12), i)
        for seed in (99, 124):
            with self.assertRaises(ValueError):
                rotation({'seed':seed}, 100, 12)

    def test_continuous_contexts(self):
        x = np.zeros((3, 224))
        x[1, [0, 34, 8, 42, 5, 39, 14, 48, 110]] = [1, .1, .5, .25, 1, .5, .3, .2, .25]
        x[2, :] = 2.
        np.testing.assert_allclose(contexts(x), [
            [1, 1, 0, 0, 1, 1, 0],
            [1, .5, 0, .5, .8, .5, .75],
            [1, 0, 1, 1, 0, 0, 1]])

    def test_model_order_and_saturation(self):
        x = np.zeros((1,224))
        values = design(x, np.array([[0., .6, 1.]]))
        self.assertEqual(values.shape, (1,21))
        z = logit([.001,.6,.999])
        np.testing.assert_allclose(values.reshape(7,3), [z,z,0*z,0*z,z,z,0*z])
