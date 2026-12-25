import unittest

import torch

from train_guide_value import Head
from train_world_value import joint, transfer


class WorldTests(unittest.TestCase):
    def test_views_stay_inside_the_same_deal(self):
        x = torch.arange(4*224).reshape(4, 224)
        joined = joint(x)
        for i in range(4):
            self.assertTrue(torch.equal(joined[i, :68], x[i, :68]))
            self.assertTrue(torch.equal(joined[i, 102:], x[i, 102:]))
            self.assertTrue(torch.equal(joined[i, 68:76], x[i ^ 1, 102:110]))
            self.assertTrue(torch.equal(joined[i, 76:81], x[i ^ 1, 197:202]))
            self.assertTrue(torch.equal(joined[i, 81:102], x[i ^ 1, 203:224]))
        with self.assertRaises(ValueError):
            joint(x[:3])

    def test_reuse_the_original_board_coefficients(self):
        torch.manual_seed(2)
        x = torch.rand((8, 224))
        x[:, 68:102] = x[:, :34] - x[:, 34:68]
        for width in [119, 224]:
            h = Head(width)
            scores = h(x)
            transfer(h)
            torch.testing.assert_close(h(joint(x)), scores)
