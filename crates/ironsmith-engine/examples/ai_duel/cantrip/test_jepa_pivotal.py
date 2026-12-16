"""Order symmetry, unbiased pair weighting, source separation and matched updates."""

import unittest
from pathlib import Path
import os

if Path("v125-64.pt").is_file():
    import numpy as np
    import torch
    from jepa_pivotal import OutcomePair, probabilities, losses
    from jepa_pivotal_data import windows, schedule, jobs
    from jepa_pivotal_train import parent, matched
    from jepa_pivotal_check import evaluate
    from jepa_card_train import load, inputs


@unittest.skipUnless(Path("v125-64.pt").is_file(), "requires pinned Cantrip assets")
class PivotalTest(unittest.TestCase):
    def test_swap(self):
        torch.manual_seed(15)
        head = OutcomePair(12)
        z = torch.randn(8, 12)
        a, b = [torch.randn(8, 2, 12) for _ in range(2)]
        c, d = head(z, a, b)
        r, s = head(z, a.flip(1), b.flip(1))
        torch.testing.assert_close(r, c)
        torch.testing.assert_close(s, -d)
        p = probabilities(c, d)
        torch.testing.assert_close(probabilities(r, s), p.flip(1))
        torch.testing.assert_close(p.sum(1), torch.ones(8))
        self.assertTrue(torch.all((p >= 0) & (p <= 1)))

    def test_shape(self):
        with self.assertRaises(ValueError):
            OutcomePair(4)(torch.ones(8, 4), torch.ones(8, 3, 4), torch.ones(8, 3, 4))

    def test_correct_resampling(self):
        data = dict(
            action=torch.tensor([[1, 2], [1, 2], [1, 2], [4, 4]]),
            win=torch.tensor([[1.0, 1.0], [1.0, 0.0], [1.0, 0.0], [0.0, 0.0]]),
        )
        a = torch.ones(4, requires_grad=True)
        d = torch.zeros(4, requires_grad=True)
        hit, side = losses(dict(change=a, direction=d), data)
        x = torch.tensor(1.0)
        torch.testing.assert_close(
            hit,
            0.5 * (torch.nn.functional.softplus(x) + torch.nn.functional.softplus(-x)),
        )
        torch.testing.assert_close(side, torch.tensor(np.log(2), dtype=torch.float32))
        (hit + side).backward()
        self.assertLess(d.grad[1], 0)
        self.assertEqual(d.grad[0], 0)
        self.assertEqual(a.grad[3], 0)
        self.assertEqual(d.grad[3], 0)

    def test_tied_outcome(self):
        a = torch.zeros(2, requires_grad=True)
        data = dict(
            action=torch.tensor([[3, 1], [-1, -1]]),
            win=torch.tensor([[0.0, 0.0], [1.0, 1.0]]),
        )
        hit, side = losses(dict(change=a, direction=a), data)
        self.assertGreater(hit, 0.0)
        self.assertEqual(side, 0.0)
        data["action"][:, 1] = data["action"][:, 0]
        self.assertEqual(sum(losses(dict(change=a, direction=a), data)), 0.0)

    def test_schedule(self):
        plan = schedule(jobs(0), jobs(1))
        self.assertEqual(plan["train_deals"], 4800)
        self.assertEqual(len(set(plan["train_ids"])), 4800)
        self.assertEqual(len(plan["test"]), 88)
        self.assertEqual(plan["previously_checked_matchups"], 84)
        shards = [tuple(v) for group in windows() for v in group]
        self.assertEqual(len(shards), len(set(shards)))
        self.assertEqual(len(shards), 87)

    def test_disallow_reuse(self):
        a, b = jobs(0), jobs(1)
        a[-1]["pair"] = a[0]["pair"][::-1]
        with self.assertRaises(ValueError):
            schedule(a, b)
        a = jobs(0)
        a[-1]["seeds"][0] = b[0]["seeds"][0]
        with self.assertRaises(ValueError):
            schedule(a, b)

    def test_inconsistent_input_order(self):
        r = dict(index=0, step=100, seen=100, examples=86, batch_order="a", data="x")
        matched(dict(jepa=[r], control=[r]))
        with self.assertRaises(ValueError):
            matched(dict(jepa=[r], control=[dict(r, batch_order="b")]))

    def test_report(self):
        y = np.tile([1, -1], 88)
        perfect = np.eye(3)[y + 1]
        pre = dict(target=y, group=np.repeat(np.arange(88), 2), deal=np.arange(176))
        for arm in ("jepa", "control"):
            pre[arm] = perfect if arm == "jepa" else perfect[:, ::-1]
            pre[arm + "_parent"] = pre[arm + "_q"] = y * 0.0
        d = evaluate(pre)
        self.assertEqual(d["primary"]["interval95"], [-4.0, -4.0])
        self.assertEqual(d["methods"]["jepa"]["pair"]["net"], 88)

    @unittest.skipUnless(
        os.environ.get("JEPA_PIVOTAL"), "requires paired training shards"
    )
    def test_warm_start_on_training_pairs(self):
        a = Path(os.environ["JEPA_PIVOTAL"])
        d = load(a / "card-data-0/050.npz")
        t = d["examples"]
        t = t[t["action"] != t["base"]][:7]
        self.assertEqual(len(t), 7)
        x = inputs(d, t["state"], t["seat"])
        pair = torch.from_numpy(
            np.column_stack([t["action"], t["base"]]).astype("int64")
        )
        j, c = [parent(a, k).eval() for k in ("jepa", "control")]
        for v, w in zip(j.pair.parameters(), c.pair.parameters(), strict=True):
            self.assertTrue(torch.equal(v, w))
        for net in (j, c):
            pred, q = net.predict(x, pair)
            rev, r = net.predict(x, pair.flip(1))
            torch.testing.assert_close(pred, rev.flip(1))
            torch.testing.assert_close(q, -r)
            same, _ = net.predict(x, pair[:, 0:1].expand_as(pair))
            self.assertTrue((same[:, 1] == 1.0).all())
