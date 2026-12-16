import itertools, math, unittest
import numpy as np
import torch
from jepa_hand_data import target
from jepa_hand_sampler import (
    STEPS,
    Rates,
    align,
    weight,
    log_specific,
    exact,
    multiplicity,
)
from jepa_hand_fit import interval


class Hands(unittest.TestCase):
    def test_orders(self):
        rates = [0.14, 1.7, 2.1, 5.0]
        r = 3.6
        p = 0
        for order in itertools.permutations(rates):
            mass = sum(rates) + r
            path = 1
            for v in order:
                path *= v / mass
                mass -= v
            p += path
        self.assertAlmostEqual(exact([rates + [0]], [r])[0], p)

    def test_normalized(self):
        # 3 A, 2 B, 1 C. Hands with repeated names and unequal rates.
        m = [3, 2, 1]
        total = 0
        for y in itertools.product(range(4), range(3), range(2)):
            if sum(y) != 3:
                continue
            w = [0.12, 3.3, 1.1]
            selected = np.repeat(w, y)
            prob = exact([selected], [np.dot(w, np.subtract(m, y))])[0]
            total += prob * math.exp(multiplicity(m, y))
        self.assertAlmostEqual(total, 1.0)

    def test_uniform(self):
        y = [2, 1, 3]
        p = exact([[1] * 6], [54])[0]
        self.assertAlmostEqual(p * math.comb(60, 6), 1)
        self.assertAlmostEqual(
            math.exp(multiplicity([4, 4, 52], y)), 6 * 4 * math.comb(52, 3)
        )

    def test_integral(self):
        rates = torch.tensor(
            [[0.5, 1, 2, 0], [0.6, 2, 1, 4], [2, 1, 0, 0]], requires_grad=True
        )
        r = torch.tensor([33.0, 12.0, 5.0], requires_grad=True)
        score = log_specific(rates, r)
        np.testing.assert_allclose(
            score.detach().numpy(), np.log(exact(rates.detach(), r.detach())), atol=1e-8
        )
        score.sum().backward()
        self.assertTrue((rates.grad[rates > 0] > 0).all())
        self.assertTrue((rates.grad[rates == 0] == 0).all())
        self.assertTrue((r.grad < 0).all())

    def test_malformed(self):
        for a, b in [([[1, -1]], [1]), ([[1, 0, 1]], [3]), ([[4]], [0])]:
            with self.assertRaises(ValueError):
                exact(a, b)

    def test_alignment(self):
        meta = np.array(
            [
                [0, 0, 101, 0, 2, 0, 2, 1],
                [0, 0, 101, 1, 2, 2, 1, 1],
                [0, 0, 101, 0, 3, 3, 2, 1],
                [0, 0, 101, 0, 4, 5, 1, 0],
                [0, 0, 101, 0, 6, 6, 1, 1],
                [0, 0, 102, 0, 7, 7, 1, 1],
            ]
        )
        links = align(meta, [31, 17, 17, 17, 31, 17, 17, 17])
        self.assertEqual(links[0].tolist(), [0] * STEPS)
        self.assertEqual(links[6].tolist(), [0, 2, 4, 6])
        self.assertEqual(links[5].tolist(), [0, 0, 1, 5])
        self.assertEqual(links[7].tolist(), [0, 0, 0, 7])
        self.assertEqual(links[8].tolist(), [0, 0, 0, 8])
        with self.assertRaises(ValueError):
            align(np.array([meta[0], meta[0]]), [31, 17])

    def test_mask(self):
        x = torch.randn(10, 3)
        model = Rates(3).eval()
        a = model(x, torch.tensor([[0, 0, 0, 1], [0, 0, 0, 2]]))
        b = model(x, torch.tensor([[1], [2]]))
        self.assertTrue(torch.allclose(a, b))

    def test_weight(self):
        group = torch.tensor([0, 0, 1])
        w = weight(torch.tensor([60.0, -30.0, -45.0]), group, 2)
        self.assertTrue(((w > 0.05) & (w < 20.0)).all())
        self.assertEqual(float(w[-1]), 1.0)
        self.assertAlmostEqual(float(w[0] * w[1]), 1.0, places=5)

    def test_labels(self):
        v = dict(
            complete=True,
            names=np.array([20, 30]),
            copies=np.array([4, 2]),
            known=[20],
            unknown=3,
        )
        reason, y = target(v, [20, 20, 30, 20])
        self.assertEqual(reason, "scored")
        self.assertEqual(y.tolist(), [2, 1])
        self.assertEqual(target(v, [20, 30, 30, 30])[0], "outside")
        self.assertEqual(target(v, [30, 30, 30, 30])[0], "mismatch")
        self.assertEqual(target(v, [20, 30, 30, 40])[0], "outside")
        self.assertEqual(
            target({**v, "complete": False}, [20, 30, 30, 20])[0], "incomplete"
        )

    def test_grouping(self):
        out = interval(np.array([1.0, 1.0, -1.0]), np.array([1, 1, 2]))
        self.assertAlmostEqual(out["mean"], 1 / 3)
        self.assertEqual(out["interval95"], [-1.0, 1.0])
        self.assertEqual(out["groups"], 2)
