"""Guard the strategic training split, label direction and feature scaling."""

import unittest
from copy import deepcopy
import torch
from run_catalog import interventions
from train_strategy import prepare, tensors, advantage, tensor


def trace():
    data = {
        "decks": [
            dict(format="legacy", split="train" if i < 12 else "test")
            for i in range(16)
        ]
    }
    base = dict(
        strategy=1,
        seat=2,
        pair=[0, 1],
        probe=0,
        seed=16020000,
        winner=0,
        error=None,
        boards=[[t, (t - 1) % 2, [float(t)] * 44] for t in [1, 2, 3, 4]],
        menus=[
            dict(
                kind="priority", turn=2, p=1, alt=False, rows=[[0.0] * 316, [1.0] * 316]
            ),
            dict(
                kind="attack",
                turn=3,
                p=0,
                alt=False,
                rows=[[0.0] * 69, [1.0] * 69],
                projected=[[0.0] * 45, [1.0] * 45],
            ),
        ],
        material=[[t, 1.0] for t in [1, 2, 3, 4]],
    )
    games = [base]
    for p in [1, 2]:
        b = deepcopy(base)
        b.update(probe=p, winner=1)
        b["menus"][p - 1]["alt"] = True
        games.append(b)
    return data, games


class StrategyTests(unittest.TestCase):
    def test_families_and_determinism(self):
        _, games = trace()
        self.assertEqual(sorted(interventions(games[0], 2)), [1, 2])
        self.assertEqual(interventions(games[0], 1), interventions(games[0], 1))

    def test_holdout_and_orphan_rejection(self):
        data, games = trace()
        for pair in [[0, 12], [0, 9], [0, 0], [-1, 0]]:
            with self.assertRaises(ValueError):
                prepare(data, [dict(games[0], pair=pair)])
        with self.assertRaises(ValueError):
            prepare(data, games[1:])
        with self.assertRaises(ValueError):
            prepare(data, games + games[1:])
        held, _ = prepare(data, [dict(g, pair=[8, 9]) for g in games])
        self.assertTrue(held[0][0])

    def test_prefix_must_match_and_only_one_intervention_is_allowed(self):
        data, games = trace()
        games[2]["boards"][0][2][0] = 3.0
        with self.assertRaises(ValueError):
            prepare(data, games)
        data, games = trace()
        games[1]["menus"][1]["alt"] = True
        with self.assertRaises(ValueError):
            prepare(data, games)

    def test_value_orientation_and_no_duplicate_prefix(self):
        data, games = trace()
        records, _ = prepare(data, games[::-1])
        batch = tensors(records)
        self.assertEqual(batch["boards"][1].tolist(), [1, 0, 1, 0, 0, 1, 1])
        critic = torch.nn.Linear(44, 1)
        for kind, expected in [("priority", 1.0), ("attack", -1.0)]:
            self.assertEqual(advantage(critic, batch[kind]).item(), expected)
        self.assertEqual(batch["priority"][3][0].tolist(), [[-1, -1], [1, 1]])

    def test_tied_game_uses_acting_seat_future_value(self):
        data, games = trace()
        games[1]["winner"] = 0
        games[1]["boards"][2][2][0] = 5.0
        critic = torch.nn.Linear(44, 1)
        with torch.no_grad():
            critic.weight.zero_()
            critic.weight[0, 0] = 1.0
            critic.bias.zero_()
        batch = tensors(prepare(data, games)[0])
        self.assertLess(advantage(critic, batch["priority"]).item(), 0.0)

    def test_scaled_board_cap_is_finite(self):
        self.assertEqual(tensor([-2000.0, 2.0, 2000.0]).tolist(), [-6.0, 2.0, 6.0])
        with self.assertRaises(ValueError):
            tensor([float("nan")])


if __name__ == "__main__":
    unittest.main()
