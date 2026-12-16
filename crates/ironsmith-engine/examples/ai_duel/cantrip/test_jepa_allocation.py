"""Inference, paired voting, and exclusion of later observations in allocation."""

import unittest
import numpy as np
from jepa_allocation import allocate, features, encode, predict, density, observation
from jepa_allocation_audit import walk


class Allocation(unittest.TestCase):
    def setUp(self):
        self.f = dict(
            feature=np.array([0, -2, -2]),
            left=np.array([1, 0, 0]),
            right=np.array([2, 0, 0]),
            cut=np.array([0.5, -1, -1]),
            start=np.array([0]),
            leaf=np.array(
                [[0.0, 0.0, 0.0, 0.0], [0.9, 0.7, 0.5, 1.0], [0.1, 0.1, 0.0, 1.0]]
            ),
        )
        self.z = np.array([[0.25], [0.6]])
        self.x = np.full((2, 3, 4, 3), 0.5)
        self.t = np.zeros((2, 3, 4), bool)
        self.ctx = np.array(
            [encode("cast", "pass", 4, False, 3, False, "Type: Instant")] * 4
        )

    def test_prediction(self):
        pred = predict(self.f, self.z)
        self.assertTrue(np.array_equal(pred, self.f["leaf"][1:]))
        self.assertTrue(np.allclose(density(pred, "context"), [0.6, 0.05]))
        self.assertTrue(np.allclose(density(pred, "imitation"), [0.9, 0.1]))
        with self.assertRaises(ValueError):
            predict(self.f, self.z * np.nan)

    def test_real_forest_decoder(self):
        f = {
            k: np.tile(v, 128) if v.ndim == 1 else np.tile(v, (128, 1))
            for k, v in self.f.items()
        }
        f["start"] = np.arange(128) * 3
        for k in ("left", "right"):
            f[k] += np.repeat(f["start"], 3)
        self.assertTrue(np.allclose(predict(f, self.z), walk(self.z, f)))
        f["left"][0] = 4
        with self.assertRaises(ValueError):
            walk(self.z, f)

    def test_shallow_features_only(self):
        a = features(self.x, self.t, self.ctx, "context")
        self.x[:, :, 1:] = np.nan
        self.t[:, :, 2:] = True
        b = features(self.x, self.t, self.ctx, "context")
        self.assertTrue(np.array_equal(a, b))
        self.assertEqual(len(a), 4)
        self.assertTrue(
            np.array_equal(
                features(self.x, self.t, self.ctx, "bare"),
                features(self.x, self.t, self.ctx * 0, "bare"),
            )
        )

    def test_another_action_cannot_borrow_a_tied_score(self):
        self.x[:, 2, 0] = 0.75
        self.f["feature"][0] = features(self.x, self.t, self.ctx, "bare").shape[1]
        self.ctx[1::2, 0] = 1
        self.ctx[::2, 0] = 0
        rule = dict(arm="context", cutoff=0.4)
        self.assertFalse(allocate(self.x, self.t, self.ctx, self.f, rule)[0].any())
        self.ctx[1, 0] = 0
        self.assertTrue(
            np.array_equal(
                allocate(self.x, self.t, self.ctx, self.f, rule)[0], [True, False]
            )
        )
        self.t[1, 0, :] = True
        self.x[1, 0, :, :] = 1.0
        self.assertTrue(allocate(self.x, self.t, self.ctx, self.f, rule)[0].all())

    def test_hidden_information_is_rejected(self):
        for k in (
            "seed",
            "truth",
            "end",
            "winner",
            "sampled_opponent",
            "outcome",
            "pair",
            "label",
        ):
            with self.assertRaises(ValueError):
                observation({k: 1}, [0, 1], [])
