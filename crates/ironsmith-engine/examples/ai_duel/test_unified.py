import json
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

import torch
from train_unified import objective, read, real


class UnifiedTests(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.file = Path(tmp.name) / "rows.jsonl"
        self.x = [1, 0, 0] + [0] * 45
        self.y = dict(win=0, search=0.5, threat=[False, True], finished_in_window=False)
        self.row = dict(
            seed=0,
            kind=0,
            depth=5,
            base=self.y,
            labels=[self.y, dict(self.y, win=1)],
            pick=0,
            x=[self.x, self.x],
        )

    def save(self, *records):
        self.file.write_text("".join(json.dumps(r) + "\n" for r in records))
        return [self.file]

    def test_terminal_win_is_separate_from_material_lead(self):
        rows, counts = read(self.save(self.row))
        self.assertEqual(rows[0][4][0][:2], [0, 0.5])
        self.assertEqual(counts["after_cutoff"], 2)
        self.assertEqual(counts["flips"], 1)

    def test_invalid_search_data_rejected(self):
        for bad in (
            dict(pick=1),
            dict(depth=4),
            dict(labels=[self.y]),
            dict(labels=[self.y, dict(self.y, win=None)]),
            dict(labels=[self.y, dict(self.y, threat=[True])]),
        ):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                read(self.save(dict(self.row, **bad)))
        with self.assertRaises(ValueError):
            read(self.save(self.row, self.row))

    def test_constructed_outcome_uses_actor_seat(self):
        row = dict(
            seed=10,
            error=None,
            seat=2,
            winner=1,
            decisions=[dict(p=p, x=self.x, kind=0) for p in [0, 1]],
        )
        _, targets, n = real(self.save(row), set())
        self.assertEqual(n, 1)
        self.assertEqual(targets.tolist(), [0, 1])
        with self.assertRaises(ValueError):
            real(self.save(row), {10})
        with self.assertRaises(ValueError):
            real(self.save(dict(row, winner=None)), set())

    def test_policy_prefers_a_terminal_win_and_masks_padding(self):
        z = torch.zeros(1, 3, 5, requires_grad=True)
        y = torch.tensor([[[0.0, 1, 0, 0], [1, -1, 0, 0], [1, 1, 0, 0]]])
        mask = torch.tensor([[True, True, False]])
        loss = objective(z, y, mask)
        loss.backward()
        self.assertGreater(z.grad[0, 0, 0].item(), 0)
        self.assertLess(z.grad[0, 1, 0].item(), 0)
        self.assertEqual(z.grad[0, 2].abs().sum().item(), 0)
        self.assertEqual(loss.item(), objective(z[:, :2], y[:, :2], mask[:, :2]).item())
