"""Ensure whole-game splits, native outcomes and teacher labels stay distinct."""
import json
from pathlib import Path
import tempfile
import unittest

import torch

import train
import train_combat as combat


def example(seed):
    board = [0.] * 44
    rows = [[0.] * 68 + [float(i == 0)] for i in range(3)]
    outcomes = [[board, None], [board, 0.], [board, 1.]]
    return dict(seed=seed, schema=combat.DATA, advanced=True, winner=1,
                boards=[[0, board], [1, board]], events=[{}, {}],
                menus=[dict(prior=0, rows=rows, outcomes=outcomes)])


class CombatTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.path = Path(self.temp.name) / "games.jsonl"

    def read(self, *games):
        self.path.write_text("".join(json.dumps(g) + "\n" for g in games))
        return combat.read_games(self.path)

    def test_no_branch_leaks_between_game_splits(self):
        training, held = self.read(example(5), example(2))
        self.assertEqual(([g["seed"] for g in training], [g["seed"] for g in held]), ([2], [5]))
        x, y = combat.boards(training)
        self.assertEqual(x.shape, (2, 44))
        self.assertEqual(y.tolist(), [0., 1.])

    def test_rejects_reused_seed_bad_prior_and_partial_outcomes(self):
        with self.assertRaises(ValueError):
            self.read(example(5), example(2), example(5))
        for key, bad in [("prior", 1), ("outcomes", []), ("rows", [[1.]])]:
            item = example(2)
            item["menus"][0][key] = bad
            with self.assertRaises(ValueError):
                self.read(example(5), item)

    def test_terminal_branches_outrank_predictions(self):
        value = train.make_model(None, 44)
        _, _, labels, _, scores, prior = combat.label(value, [example(2)])
        self.assertEqual(prior.tolist(), [0])
        self.assertEqual(labels.tolist(), [2])
        self.assertEqual(scores[0, 1:].tolist(), [-1., 2.])

    def test_padding_reproduces_previous_evaluator_before_fitting(self):
        torch.manual_seed(3)
        previous = train.make_model(None, 20)
        x = torch.rand(5, 44)
        state = train.export_weights(previous, x[:, :20], "old", {})
        extended = combat.warm(state, "old", 20, 44)
        torch.testing.assert_close(previous(x[:, :20]), extended(x))


if __name__ == "__main__":
    unittest.main()
