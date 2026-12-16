import unittest
import numpy as np
import torch
from jepa_hand_text import basis, context, logrates, fit, gather
from jepa_hand_sampler import Rates, weight, exact


class TestHandText(unittest.TestCase):
    def test_text_shuffle(self):
        x = np.random.default_rng(112).normal(size=(46, 64)).astype("f")
        a = basis(x, "text")
        b = basis(x, "shuffled")
        self.assertTrue(torch.equal(b, basis(x, "shuffled")))
        self.assertTrue((a[0] == 0).all() and (b[0] == 0).all())
        self.assertFalse(torch.equal(a, b))
        self.assertEqual(sorted(map(tuple, a.tolist())), sorted(map(tuple, b.tolist())))
        self.assertIsNone(basis(x, "name"))

    def test_frozen(self):
        torch.manual_seed(22)
        net = Rates(6).eval().requires_grad_(False)
        x = torch.randn(9, 6)
        links = torch.tensor([[0, 0, 1, 3], [0, 0, 2, 4], [5, 6, 7, 8]])
        z, c = context(net, x, links)
        self.assertTrue(torch.equal(z, net(x, links)))
        self.assertEqual(tuple(c.shape), (3, 25))
        self.assertTrue((c[:, 0] == 1).all())
        g = torch.tensor([0, 0, 0])
        slots = torch.tensor([[1, 1, 2]])
        m = torch.tensor([0.0, 1.0, 2.0])
        ids = torch.tensor([2, 1, 3])
        b = (z, c, ids, g, slots, m)
        w = logrates(b, torch.zeros(4, 25))
        self.assertTrue(torch.equal(w, weight(z, g, 1)))
        taken, other = gather(b, w)
        self.assertEqual(taken[0].tolist(), [w[0], w[0], w[1]])
        torch.testing.assert_close(other[0], w[1] + 2 * w[2])
        self.assertGreater(exact(taken.numpy(), other.numpy())[0], 0.0)

    def test_learning(self):
        # One card is chosen more often than uniform. Never update unseen cards.
        n = 18
        c = torch.zeros(n * 2, 25)
        c[:, 0] = 1
        slots = torch.arange(1, 2 * n, 2)[:, None]
        b = (
            torch.zeros(n * 2),
            c,
            torch.tensor([1, 2] * n),
            torch.arange(n).repeat_interleave(2),
            slots,
            torch.tensor([0.0, 1.0] * n),
        )
        table, loss = fit([b], None, 4)
        self.assertGreater(table[1, 0], table[2, 0])
        self.assertTrue((table[[0, 3]] == 0).all())
        self.assertLess(loss["final"], loss["initial"])
        f = torch.tensor([[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 0.0]])
        theta, _ = fit([b], f, 4)
        torch.testing.assert_close(table[1:3], theta)
        self.assertTrue(torch.equal((f @ theta)[3], table[1]))
