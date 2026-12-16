"""Independence, symmetry, link integrity and training tests for paired outcomes."""

import json
import os
from pathlib import Path
import unittest

if Path("v125-64.pt").exists():
    import numpy as np
    import torch
    from jepa_card_data import EXAMPLE
    from jepa_joint_fit import merge, buckets, predict, read, fit, summarize
    from jepa_joint_outcomes import (
        Joint,
        Guide,
        advantage,
        labels,
        objective,
        prediction_loss,
    )
    from jepa_siblings import layout


@unittest.skipUnless(Path("v125-64.pt").exists(), "requires prepared Cantrip archive")
class JointTests(unittest.TestCase):
    def setUp(self):
        torch.set_num_threads(1)
        torch.manual_seed(741)
        self.net = Joint(12)
        with torch.no_grad():
            self.net.context[-1].weight.normal_(0, 0.2)
            self.net.residual.weight.normal_(0, 0.2)
        self.x = torch.randn(8, 2, 12)
        self.g = torch.rand(8, 2)
        self.h = torch.arange(8) % 2
        self.y = torch.randint(0, 3, (8, 2)).float() / 2

    def test_swap(self):
        z = self.net.body(self.x)
        a, va = self.net.joint(z, self.g)
        b, vb = self.net.joint(z.flip(1), self.g.flip(1))
        torch.testing.assert_close(a, b[:, [0, 2, 1, 3]])
        torch.testing.assert_close(advantage(a), -advantage(b))
        torch.testing.assert_close(
            objective(a, va, self.y), objective(b, vb, self.y.flip(1))
        )
        torch.testing.assert_close(
            self.net.predict(z, self.h), -self.net.predict(z.flip(1), self.h)
        )

    def test_identical_and_fractional(self):
        z = self.net.body(self.x[:, :1].expand(-1, 2, -1))
        a, _ = self.net.joint(z, self.g[:, :1].expand(-1, 2))
        torch.testing.assert_close(advantage(a), torch.zeros(8), atol=0, rtol=0)
        y = torch.cartesian_prod(torch.arange(3), torch.arange(3)).float() / 2
        l = labels(y)
        self.assertTrue((l >= 0).all())
        torch.testing.assert_close(l.sum(-1), torch.ones(9))
        torch.testing.assert_close(l[:, 2] - l[:, 1], y[:, 1] - y[:, 0])
        torch.testing.assert_close(l[:, 1] + l[:, 3], y[:, 0])

    def test_future_is_stop_gradient(self):
        z = self.net.body(self.x)
        with self.assertRaises(ValueError):
            prediction_loss(self.net, z, self.h, z)
        target = self.net.target()
        value = prediction_loss(self.net, z, self.h, target(self.x.roll(1, 0)))
        value.backward()
        self.assertTrue(self.net.transition[0].weight.grad.abs().sum() > 0)
        self.assertTrue(all(p.grad is None for p in target.parameters()))
        self.assertEqual(
            float(prediction_loss(self.net, z.detach(), self.h, torch.zeros_like(z))), 0
        )

    @staticmethod
    def examples():
        x = np.zeros(5, dtype=EXAMPLE)
        x["action"] = x["base"] = -1
        x["action"][0] = 4
        x["base"][0] = 3
        x["turn"] = [1, 2, 2, 3, 3]
        x["state"] = [1, 5, 6, 8, 9]
        x["future"] = x["reference"] = -1
        x["future"][:3, 0] = [6, 8, 9]
        x["reference"][0, 0] = 5
        x["winner"] = [1, 0, 1, 0, 1]
        x["teacher"] = x["winner"]
        x["teacher"][0] = 0
        return x

    def test_link_and_rebase(self):
        ids, seats, p = layout(self.examples())
        np.testing.assert_array_equal(ids, [5, 6, 8, 9])
        np.testing.assert_array_equal(p["pairs"], [[0, 1], [2, 3]])
        self.assertEqual(p["outcome"].tolist(), [1])
        p["x"] = np.zeros((4, 12), np.float32)
        q = merge([p, p])
        np.testing.assert_array_equal(
            q["queries"], [[[0, 1], [-1, -1]], [[4, 5], [-1, -1]]]
        )
        np.testing.assert_array_equal(q["future"][4], [6, -1])
        np.testing.assert_array_equal(q["pairs"][2], [4, 5])

    def test_bad_links(self):
        for key, value in [("deal", 123), ("turn", 7), ("seat", 1), ("winner", 0)]:
            x = self.examples()
            x[key][2] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                layout(x)
        with self.assertRaises(ValueError):
            read(None, 1, 25, None)

    def test_no_outcomes_as_inputs(self):
        _, _, p = layout(self.examples())
        p.update(x=torch.randn(4, 12), guide=torch.rand(4))
        a, mask = predict(p, {"jepa": [self.net]})
        p["outcome"][:] = -1
        p["y"][:] = 0
        b, _ = predict(p, {"jepa": [self.net]})
        np.testing.assert_array_equal(a["jepa"], b["jepa"])
        self.assertFalse(mask[0, 1])
        self.assertTrue(np.isnan(a["jepa"][0, 1]))

    @unittest.skipUnless(os.getenv("SIBLING_ROOT"), "needs extracted training data")
    def test_original_forecasts_and_one_epoch(self):
        root = Path(os.environ["SIBLING_ROOT"])
        with np.load(root / "siblings-38/000.npz", allow_pickle=False) as f:
            d = {k: f[k] for k in f.files}
        d["x"] = torch.from_numpy(d["x"])
        d["guide"] = Guide(root)(d["x"])
        net, history = fit(d, 0.25, seed=10, epochs=1)
        self.assertGreater(history[0]["future_pairs"], 0)
        pred, mask = predict(d, {"jepa": [net]})
        with np.load(root / "views-38/000.npz", allow_pickle=False) as f:
            x = f["x"]
            guide = 0.65 * torch.from_numpy(x[:, :, :4]).sigmoid().mean(
                2
            ) + 0.35 * torch.from_numpy(x[:, :, 4:7]).sigmoid().mean(2)
            expected = {
                (deal, turn, seat, int(depth == 3)): (
                    float(v[1] - v[0]),
                    float(y[1] - y[0]),
                )
                for deal, turn, seat, depth, v, y in zip(
                    f["deal"],
                    f["turn"],
                    f["seat"],
                    f["depth"],
                    guide,
                    f["y"],
                    strict=True,
                )
            }
        self.assertEqual(int(mask.sum()), len(expected))
        for i, h in zip(*np.nonzero(mask)):
            v, label = expected[
                d["root_deal"][i], d["root_turn"][i], d["root_seat"][i], h
            ]
            self.assertAlmostEqual(pred["guide"][i, h], v, places=5)
            self.assertEqual(label, d["outcome"][i])
