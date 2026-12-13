"""Regression tests for the open-list training path."""
import json
from pathlib import Path
import tempfile
import unittest

import torch

import train
import train_combat
import train_distill
import train_interactive as ai


def game(seed, winner=0):
    x = [0.] * 22
    x[17] = 1.
    risk = [0.] * 56
    risk[45] = 0.2
    risk[55] = 0.5
    return dict(schema=ai.DATA, seed=seed, winner=winner,
                starting_decks=[{"Surge": 4, "Land": 36}, {"Flare": 3, "Land": 37}],
                boards=[[0, [0.] * 44]],
                lessons=[dict(seat=0, next=0, reserve=[[x, 0.07]], risk=risk),
                         dict(seat=1, next=1, reserve=[[x, 0.]], risk=risk)])


class InteractiveTests(unittest.TestCase):
    def load(self, games):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "practice.jsonl"
            path.write_text("".join(json.dumps(g) + "\n" for g in games))
            return ai.read_games(path)

    def test_split_by_deal_and_reject_repeated_or_misaligned_samples(self):
        first, second = game(1), game(5)
        self.assertEqual(self.load([second, first]), [[first], [second]])
        with self.assertRaises(ValueError):
            self.load([first, second, first])
        for key, value in (("next", 2), ("seat", 1), ("risk", [0.] * 55),
                           ("reserve", [[[0.] * 22, float("nan")]])):
            bad = game(2)
            bad["lessons"][0][key] = value
            with self.assertRaises(ValueError):
                self.load([first, second, bad])

    def test_result_only_changes_labels_and_terminal_seat_is_relative(self):
        net = train.make_model(None, 44)
        a = ai.tensors([game(1, 0)], net)
        b = ai.tensors([game(1, 1)], net)
        self.assertTrue(torch.equal(a[0][0], b[0][0]))
        self.assertTrue(torch.equal(a[1][0], b[1][0]))
        self.assertEqual(a[1][2].tolist(), [1., 0.])
        self.assertEqual(b[1][2].tolist(), [0., 1.])
        self.assertEqual(float(a[1][1][1]), 0.)
        self.assertEqual(float(b[1][1][1]), 1.)
        self.assertEqual(float(ai.tensors([game(1, None)], net)[1][1][1]), 0.5)

    def test_train_two_heads_without_modifying_baseline(self):
        initial = train_combat.export(train.make_model(None, 44), torch.zeros(1, 44),
                                      train_distill.STUDENT, {})
        policy = dict(combat=dict(student=initial, lookahead=False, interaction="open-lists-v1"))
        games = self.load([game(1), game(5)])
        trained, report = ai.fit(policy, games, 1)
        self.assertNotIn("timing", policy["combat"])
        self.assertEqual(report["exposure"]["held"], 2)
        for head, n in (("mana", 22), ("exposure", 56)):
            weights = trained["combat"]["timing"][head]
            self.assertEqual(len(weights["input"][0]), n)
            self.assertTrue(weights["checks"])
        with self.assertRaises(ValueError):
            ai.fit(trained, games, 1)
