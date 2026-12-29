import unittest

import torch

from duel_transformer import encode
from live_transformer import Server, fit_menu, mixed_jobs, targets, update


class Connection:
    def sendall(self, data):
        self.reply = data


class TinyPolicy(torch.nn.Module):
    def __init__(self):
        super().__init__()
        self.margin = torch.nn.Parameter(torch.tensor(.25))

    def forward(self, ids, attrs, state, phase):
        kind = ids[..., 0]
        logits = (attrs[..., 0] * self.margin).masked_fill(kind != 6, -1e4)
        return logits, state[:, :6]


class LiveTests(unittest.TestCase):
    def setUp(self):
        self.net = TinyPolicy()
        self.row = encode(dict(cards=[], turn=1, phase="main", state=[0.] * 224,
                               actions=[[[0, 0], [0.] * 48], [[0, 0], [1.] * 48]]),
                          [], {}, {})

    def test_balanced_schedule_with_replacements(self):
        jobs = mixed_jobs(8, 760000000, 256, 0, 0, 10000)
        self.assertEqual(sum(len(j) == 2 for j in jobs), 128)
        self.assertEqual([j[2] for j in jobs if len(j)==3], [0,1]*64)
        self.assertEqual(len(set(j[0] for j in jobs)), 256)
        tail = mixed_jobs(8, 760020000, 4, 9996, 4997, 10000)
        self.assertEqual([j[2] for j in tail if len(j)==3], [1,0,1])
        self.assertEqual(len(mixed_jobs(8, 2, 1, 9999, 4999, 10000)[0]), 3)

    def test_crowded_board_keeps_entire_menu(self):
        obs = dict(cards=[[1, str(i), [0.] * 22] for i in range(75)],
                   actions=[[[75, 0], [0.] * 48], [[0, 1], [1.] * 48]],
                   phase="main", state=[0.] * 224, turn=9)
        compact = fit_menu(obs)
        tokens, _, _, _, start = encode(compact, [], {"74": 5}, {})
        self.assertEqual(len(tokens), 64)
        self.assertEqual(tokens[start][1], 5)
        self.assertEqual(tokens[start+1][3], 1)
        self.assertEqual(len(tokens)-start, 2)
        self.assertEqual(len(obs["cards"]), 75)

    def test_greedy_history_is_private_per_seat(self):
        actor = Server(self.net, {}, "cpu", False)
        conn, hist = Connection(), [[], []]
        actor.predict([(conn, hist, 2, 1, self.row)])
        self.assertEqual(conn.reply, bytes([1]))
        self.assertEqual(hist, [[], [(0, [1.] * 48)]])
        self.assertFalse(actor.samples)

    def test_outcome_changes_policy_gradient(self):
        for winner in (0, 1):
            net = TinyPolicy()
            sample = (0, self.row, 2, .562, .5)
            game = dict(winner=winner, seed=42, positions=[[0, 1, 1, [False]*5]])
            data = targets([game], {42: [sample]})
            update(net, torch.optim.SGD(net.parameters(), lr=.1), data, "cpu", 0)
            self.assertEqual(net.margin.item() > .25, winner == 0)
            game["positions"][0][1] = 0
            with self.assertRaises(ValueError):
                targets([game], {42: [sample]})


if __name__ == "__main__":
    unittest.main()
