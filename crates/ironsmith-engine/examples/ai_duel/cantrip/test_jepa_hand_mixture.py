import itertools, unittest, math

import torch
from jepa_hand_mixture import Hands, distribution, likelihood, pool
from jepa_hand_sampler import Rates


class MixtureTest(unittest.TestCase):
    def test_first_draw(self):
        group = torch.tensor([0, 0, 0, 1, 1])
        copies = torch.tensor([2.0, 1.0, 3.0, 4.0, 2.0])
        rates = torch.tensor(
            [[0.056, 18], [18, 0.056], [1, 4], [0.056, 0.056], [18, 18]]
        )
        p = torch.tensor([[0.33, 0.67], [0.8, 0.2]])
        w = pool(rates, p.log(), copies, group)
        self.assertTrue(((0.05 <= w) & (w <= 20)).all())
        for g in (0, 1):
            take = group == g
            logits = copies[take, None] * rates[take]
            ref = (logits / logits.sum(0)) @ p[g]
            first = copies[take] * w[take]
            torch.testing.assert_close(first / first.sum(), ref)

    def test_whole_hand(self):
        # Enumerate ordered physical draws, including two copies of one name.
        names = [0, 0, 1, 2, 3]
        copies = torch.tensor([2.0, 1.0, 1.0, 1.0], dtype=torch.double)
        group = torch.zeros(4, dtype=torch.long)
        p = torch.tensor([[0.2, 0.8]], dtype=torch.double)
        r = torch.tensor(
            [[2.0, 1.0], [2.0, 1.0], [1.0, 3.0], [1.0, 3.0]], dtype=torch.double
        )
        totals = {}
        for arm in ("mixture", "pooled"):
            w, logp = distribution(r, p.log(), copies, group, arm)
            ref = {}
            for i, j in itertools.permutations(range(5), 2):
                a, b = names[i], names[j]
                key = tuple(sorted((a, b)))
                mass = (copies[:, None] * w).sum(0)
                v = (logp.exp() * w[a] / mass * w[b] / (mass - w[a])).sum().item()
                ref[key] = ref.get(key, 0) + v
            for key, prob in ref.items():
                chosen = torch.tensor([list(key)]) + 1
                hidden = torch.bincount(chosen.flatten(), minlength=5)[1:]
                mult = math.prod(
                    math.comb(int(m), int(h)) for m, h in zip(copies, hidden)
                )
                for exact in (True, False):
                    value = (
                        likelihood(w, logp, group, chosen, copies - hidden, exact)
                        .exp()
                        .item()
                    )
                    self.assertAlmostEqual(mult * value, prob, places=9)
            self.assertAlmostEqual(sum(ref.values()), 1.0)
            totals[arm] = ref
        self.assertGreater(totals["mixture"][(0, 0)], totals["pooled"][(0, 0)])

    def test_gradient_and_context(self):
        torch.manual_seed(28)
        x = torch.randn(8, 4)
        links = torch.tensor([[0, 1], [5, 2], [6, 3], [7, 4]])
        copies = torch.tensor([2.0, 4.0, 1.0, 2.0])
        group = torch.tensor([0, 0, 1, 1])
        slots = torch.tensor([[1, 2], [4, 0]])
        other = copies - torch.tensor([1.0, 1.0, 0.0, 1.0])
        old = Rates(4).eval().requires_grad_(False)
        net = Hands(old)
        self.assertFalse(any(t.requires_grad for t in old.parameters()))
        for arm in ("pooled", "mixture"):
            net.zero_grad()
            r, p = net(x, links, copies, group, 2)
            a, b = net(x, links[:2], copies[:2], group[:2], 1)
            torch.testing.assert_close(a, r[:2])
            torch.testing.assert_close(b, p[:1])
            w, l = distribution(r, p, copies, group, arm)
            loss = -likelihood(w, l, group, slots, other).mean()
            loss.backward()
            self.assertTrue(all(torch.isfinite(t.grad).all() for t in net.parameters()))
            for head in (net.cell, net.base, net.offset, net.gate):
                self.assertTrue(
                    any(t.grad.abs().sum() > 1e-9 for t in head.parameters())
                )
