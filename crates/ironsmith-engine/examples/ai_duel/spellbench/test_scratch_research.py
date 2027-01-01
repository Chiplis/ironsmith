"""Checks for the post-12k experimental branches."""

import unittest
import numpy as np
import torch
from scratch import include_challenger, jobs_for, learner
from scratch_context import Context
from scratch_affinity import Affinity, target_terms
from scratch_plan import Unit, can_block, exchange
from scratch_combine import Combined
from scratch_effect import features
from scratch_timing import Timing
from scratch_keep import Keep


class Research(unittest.TestCase):
    def test_context(self):
        a = Affinity()
        m = Context()
        m.load_state_dict(a.state_dict(), strict=False)
        ids = torch.zeros(2, 8, 4, dtype=torch.long)
        ids[:, :, 0] = torch.tensor([8, 1, 2, 6, 6, 7, 0, 0])
        ids[:, 4, 2] = 2
        x = torch.zeros(2, 8, 64)
        x[:, 4, 7] = 1
        x[:, 3, 9] = 1
        phase = torch.tensor([0, 1])
        y, v = m(ids, x, phase)
        logits, value = a(ids, x, phase)
        self.assertTrue(torch.equal(y, logits) and torch.equal(v, value))
        (y[:, 4] - y[:, 3]).sum().backward()
        self.assertGreater(m.interaction[-1].weight.grad.abs().sum().item(), 0)
        self.assertIsInstance(
            learner(dict(affinity_since=20000, context_since=100000)), Context
        )

    def test_source(self):
        ids = torch.zeros(1, 6, 4, dtype=torch.long)
        ids[0, :, 0] = torch.tensor([8, 2, 2, 6, 6, 7])
        ids[0, 3:5, 2] = torch.tensor([1, 2])
        ids[0, 5, 1] = 9
        x = torch.zeros(1, 6, 64)
        x[0, 3:5, 7] = 1
        x[0, 1, 26] = x[0, 2, 27] = x[0, 5, 4] = 1
        x[0, 5, 63] = 1 / 6
        src, c, m = target_terms(ids, x)
        self.assertEqual(src[m].tolist(), [9, 9])
        self.assertEqual(c[m].tolist(), [[1, 0, 0, 0], [0, 1, 0, 0]])
        x[0, 5, 63] = 2 / 6
        self.assertFalse(target_terms(ids, x)[2].any())

    def test_league(self):
        jobs, roles = jobs_for(75000, 128, np.random.default_rng(42), 75000)
        before = {k: v[:] for k, v in roles.items()}
        include_challenger(roles, 128)
        for i in [0, 1]:
            self.assertEqual(sum(pair[i] == "effect" for pair in roles.values()), 12)
            self.assertEqual(
                [k for k, v in before.items() if v[i] == "live"],
                [k for k, v in roles.items() if v[i] == "live"],
            )

    def test_exchange(self):
        def unit(p, t, *flags):
            return Unit(
                1,
                p,
                t,
                tuple(int(i in flags) for i in range(11)),
                False,
                False,
                False,
                False,
                0,
            )

        self.assertFalse(can_block(unit(2, 1, 0), unit(3, 3)))
        self.assertTrue(can_block(unit(2, 1, 0), unit(3, 3, 1)))
        self.assertEqual(exchange(unit(2, 2, 2), unit(2, 2)), (False, True, 0, 0))
        self.assertEqual(exchange(unit(4, 4, 5, 6), unit(1, 1)), (False, True, 4, -3))
        self.assertEqual(exchange(unit(2, 1, 3), None), (False, False, 0, -4))

    def test_timing(self):
        ids = torch.zeros(2, 5, 4, dtype=torch.long)
        ids[:, :, 0] = torch.tensor([8, 1, 6, 6, 0])
        ids[:, 3, 1] = 5
        x = torch.zeros(2, 5, 64)
        x[:, 2, 0] = x[:, 3, 4] = x[0, 3, 37] = 1
        t = Timing()
        t.policy.weight.data.zero_()
        t.timing[5, 0] = 1
        y, _ = t(ids, x, torch.zeros(2, dtype=torch.long))
        self.assertEqual(y.argmax(1).tolist(), [3, 2])


if __name__ == "__main__":
    torch.set_num_threads(1)
    unittest.main()
