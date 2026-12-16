"""Test direction controls, accidental future access, and EMA checkpoint alignment."""

import unittest, os
from pathlib import Path
import numpy as np
import torch

from jepa_alignment import checkpoint, features, inputs
from jepa_alignment_study import direction, geometry, fit, route, report, RULES
from jepa_frontier import load


def fake():
    r = np.random.default_rng(73)
    n = 640
    active = np.arange(n) % 5 != 0
    forced = np.arange(n) % 20 == 0
    cheap = np.tile([2, 15], (n, 1))
    deep = np.where((active | forced)[:, None], np.tile([15, 154], (n, 1)), cheap)
    d = dict(
        gap=r.normal(0, 0.061, n),
        control=r.normal(size=(n, 23)),
        magnitude=r.normal(size=(n, 7)),
        deltas=r.normal(size=(n, 3, 10)),
        plain=np.column_stack((np.ones(n), r.normal(size=(n, 19)))),
        need=active,
        forced=forced,
        live=~forced,
        allowed=np.ones(n, bool),
        group=np.arange(n) // 4,
        deal=np.arange(n) // 2,
        seat=np.arange(n) % 2,
        turn=np.arange(n) + 1,
        depth=np.where(active, 9, 1),
        cheap=cheap,
        deep=deep,
        five=np.tile([6, 59], (n, 1)),
        gain=r.integers(-1, 2, n),
        family=np.full(n, "cast/pass"),
    )
    return d


class AlignmentTest(unittest.TestCase):
    def test_direction(self):
        v = np.array(
            [
                [[1.0, 0], [1.0, 0], [-1.0, 0]],
                [[1, 0], [1, 1], [1, -1]],
                [[0, 0], [0, 0], [0, 0]],
            ]
        )
        a = direction(v)
        self.assertTrue(np.array_equal(a[0, :2], [1, -1]))
        self.assertTrue(np.array_equal(a[2], np.zeros_like(a[2])))
        self.assertTrue(np.allclose(a, direction(-v)))
        self.assertTrue(
            np.allclose(
                a[:, :2], -direction(v * np.array([-1, 1, 1])[None, :, None])[:, :2]
            )
        )
        v[0, 0, 0] = np.nan
        with self.assertRaises(ValueError):
            direction(v)

    def test_placebo(self):
        v = np.array(
            [
                [[1.0, 0], [1.0, 0], [0, 1]],
                [[0, 1], [0, 1], [1, 0]],
                [[1, 0], [1, 0], [1, 0]],
            ]
        )
        stat = geometry(
            dict(deltas=v, live=np.ones(3, bool), family=np.array(["a", "a", "b"]))
        )
        self.assertEqual(stat["n"], 2)
        self.assertEqual(stat["difference"], [1.0, -1.0])
        self.assertEqual(stat["unmatched"], 1)

    def test_budget_and_sealed_targets(self):
        d = fake()
        models = {k: fit(d, k) for k in RULES}
        summary, pred = report(d, models, np.zeros(len(d["deal"]), bool))
        for k in RULES:
            m = models[k]
            cal = d["group"] % 4 == 0
            self.assertEqual(
                pred[k + "_charge"][cal].sum(0).tolist(), m["calibration"]["used"]
            )
            self.assertTrue(
                (np.array(m["calibration"]["used"]) <= m["calibration"]["budget"]).all()
            )
            self.assertTrue(pred[k + "_advance"][d["forced"]].all())
            for name in (
                "gap",
                "gain",
                "seat",
                "deal",
                "group",
                "depth",
                "turn",
                "cheap",
                "deep",
                "five",
            ):
                other = dict(d)
                del other[name]
                self.assertTrue(
                    np.array_equal(route(other, m)[1], pred[k + "_advance"])
                )
            if k != "aligned":
                # Other rules may not exploit cross-direction information.
                other = dict(d, deltas=-d["deltas"][:, ::-1])
                self.assertTrue(np.array_equal(route(other, m)[0], pred[k + "_p"]))
        self.assertEqual(summary["checks"], len(d["deal"]))

    @unittest.skipUnless(os.getenv("JEPA_ALIGN"), "needs medium predictor")
    def test_real_ordering(self):
        torch.set_num_threads(1)
        root = Path(os.environ["JEPA_ALIGN"])
        net, ema = checkpoint(root)
        with np.load(root / "card-data-0/008.npz", allow_pickle=False) as f:
            examples = f["examples"]
            examples = examples[
                (examples["base"] != examples["action"])
                & (examples["reference"][:, 0] >= 0)
                & (examples["future"][:, 0] >= 0)
            ][:4]
            shard = dict(offsets=f["offsets"], blob=f["blob"])
        s = examples["seat"]
        dest = np.column_stack((examples["reference"][:, 0], examples["future"][:, 0]))
        moves = np.column_stack((examples["base"], examples["action"])).astype(np.int64)
        x = inputs(shard, examples["state"], s)

        def one(m, targets):
            return features(
                net,
                ema,
                x,
                torch.tensor(m.copy()),
                inputs(shard, targets.reshape(-1), np.repeat(s, 2)),
            )

        a = one(moves, dest)
        b = one(moves[:, ::-1], dest[:, ::-1])
        self.assertTrue(np.allclose(a["deltas"], -b["deltas"], rtol=0, atol=3e-6))
        self.assertTrue(np.allclose(a["magnitude"], b["magnitude"], rtol=0, atol=3e-6))
        with np.load(root / "alignment/008.npz", allow_pickle=False) as f:
            self.assertTrue(
                np.allclose(f["deltas"][f["live"]][:4], a["deltas"], rtol=0, atol=1e-5)
            )
        with self.assertRaises(ValueError):
            one(moves[:, [0, 0]], dest)


if __name__ == "__main__":
    unittest.main()
