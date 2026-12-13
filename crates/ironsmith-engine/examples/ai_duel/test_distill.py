"""Student inputs are independent of the teacher's combat branches."""
import json
from pathlib import Path
import tempfile
import unittest

import torch

import train
import train_combat
import train_distill
from test_combat import example


def game(seed):
    g = example(seed)
    m = g["menus"][0]
    m["rows"][1][0] = 1.
    m["estimates"] = [[0.] * 10 + [1.] + [0.] * 34 for _ in m["rows"]]
    return g


class DistillationTests(unittest.TestCase):
    def setUp(self):
        def head(n, name):
            net = train.make_model(None, n)
            with torch.no_grad():
                for p in net.parameters():
                    p.zero_()
                net[0].weight[0, 0] = net[2].weight[0, 0] = 1.
            return train_combat.export(net, torch.zeros((1, n)), name, {})
        self.teacher = dict(planner=head(69, train_combat.ATTACK),
                            evaluator=head(44, train_combat.BOARD), lookahead=True)

    def test_search_uses_fast_prior_and_terminal_override(self):
        g = game(1)
        x, _, labels, _, scores, prior = train_distill.label(self.teacher, [g])
        self.assertEqual((int(prior[0]), int(labels[0])), (1, 2))
        self.assertAlmostEqual(float(scores[0, 1]), -0.97)
        g["menus"][0]["outcomes"] = [([0.] * 44, None)] * 3
        again, _, labels, *_ = train_distill.label(self.teacher, [g])
        self.assertTrue(torch.equal(x, again))
        self.assertEqual(int(labels[0]), 1)

    def test_reject_reordered_replay(self):
        g = game(5)
        g["menus"][0]["rows"].reverse()
        g.update(schema="ironsmith-observations-v1", extended=False)
        with tempfile.TemporaryDirectory() as root:
            path = Path(root) / "log"
            path.write_text(json.dumps(g))
            with self.assertRaises(ValueError):
                train_distill.merge([game(5)], path)

    def test_padding_cannot_win_and_lethal_beats_prior(self):
        net = train.make_model(None, 44)
        rows = torch.zeros((2, 3, 45))
        rows[0, 0, 44] = rows[1, 2, 44] = 1
        mask = torch.tensor([[True, True, True], [True, True, False]])
        scores = train_distill.predict(net, rows, mask, torch.tensor([1, 1]))
        self.assertEqual(scores.argmax(1).tolist(), [0, 1])

    def test_direct_control_has_no_projected_inputs(self):
        head = train_distill.fit_direct(self.teacher, [example(1)], [example(5)], 1)
        self.assertEqual(head["schema"], train_combat.ATTACK)
        self.assertEqual(len(head["input"][0]), 69)

    def test_fit_preserves_frozen_teacher(self):
        before = json.dumps(self.teacher)
        head = train_distill.fit(self.teacher, [game(1)], [game(5)], 1)
        self.assertEqual(head["schema"], train_distill.STUDENT)
        self.assertEqual(len(head["input"][0]), 44)
        self.assertEqual(before, json.dumps(self.teacher))
