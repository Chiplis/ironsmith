import json
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

import torch
from academy_bench import paired, validate
from train_academy import samples, objective, Specialist


class AcademyTests(TestCase):
    def test_teacher_must_have_distinct_finite_targets_and_complete_alternatives(self):
        with TemporaryDirectory() as tmp:
            p = Path(tmp) / "sample"
            m = dict(x=[[0] * 32, [1] * 32], q=[3, 3], depth=0, pick=1)
            row = dict(seed=1, family="timing", menus=[m])
            p.write_text(json.dumps(row))
            self.assertEqual(samples([p]), [])
            with self.assertRaises(ValueError):
                samples([p, p])
            m["q"] = [3, 100]
            p.write_text(json.dumps(row))
            self.assertEqual(len(samples([p])), 1)
            for bad in [[0], [0, float("nan")]]:
                m["q"] = bad
                p.write_text(json.dumps(row))
                with self.assertRaises(ValueError):
                    samples([p])

    def test_masked_padding_cannot_change_loss(self):
        model = Specialist()
        x = torch.randn(2, 3, 32)
        q = torch.tensor([[10.0, 10.0, -torch.inf], [0.0, 100.0, -torch.inf]])
        loss = objective(model, x, q)
        self.assertTrue(torch.allclose(loss, objective(model, x[:, :2], q[:, :2])))
        loss.sum().backward()
        self.assertTrue(all(torch.isfinite(p.grad).all() for p in model.parameters()))

    def test_seat_checks_and_grouped_uncertainty(self):
        pair = [1, 2]
        base = dict(probe=0, error=None, winner=0, pair=pair, seed=5)
        with self.assertRaises(ValueError):
            validate([dict(base, seat=0)] * 2, pair, 5)
        rows = [
            dict(
                seed=i, seat=j, deck_id=j, opponent_id=1 - j, won=j, changed=0, waited=0
            )
            for i in range(2)
            for j in range(2)
        ]
        result = paired(rows)
        self.assertEqual(result["splits"], 2)
        self.assertEqual(result["matchups"], 1)
        self.assertIsNone(result["interval"])
