import unittest
from copy import deepcopy

import torch

from report_coach import search_audit, verify_update
from train_coach import check_label, loss, prepare


def lesson():
    return dict(
        menu=dict(alt=False, kind="attack", p=1),
        scores=[[1.0, 0.4, 0.0, 0.6], [0.0, 0.4, 1.0, 0.6]],
        values=[0.5, 0.6],
        chosen=1,
        follow=4,
        terminal=1,
    )


def schedule():
    data = {
        "decks": [
            dict(format="legacy", split="train" if i < 8 else "test") for i in range(12)
        ]
    }
    games = [
        dict(
            pair=[2 * i, 2 * i + 1],
            seed=17000000 + i * 100,
            seat=2,
            probe=0,
            error=None,
            lessons=[lesson()],
            stopped=None,
            skips={},
        )
        for i in range(4)
    ]
    return data, games


class CoachTests(unittest.TestCase):
    def test_one_choice_across_worlds(self):
        item = lesson()
        delta, short = check_label(item)
        self.assertAlmostEqual(delta, 0.1)
        self.assertEqual(short, 0)
        item["values"][0] = 1.0  # Would require knowing the hidden world.
        with self.assertRaises(ValueError):
            check_label(item)

    def test_rejects_nonfinite_missing_and_wrong_winner(self):
        for key, val in [
            ("chosen", 0),
            ("scores", [[1.0, 0.0]]),
            ("values", [0.5, float("nan")]),
            ("scores", [[0.0, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, float("nan")]]),
        ]:
            with self.subTest(key=key), self.assertRaises(ValueError):
                check_label(dict(lesson(), **{key: val}))

    def test_margin_and_neutral_labels(self):
        tied = lesson()
        tied.update(scores=[[0.5, 0.51, 0.5, 0.51]] * 2, values=[0.5, 0.51], chosen=0)
        delta, _ = check_label(tied)
        z = torch.tensor([1.0, -1.0, 0.02], requires_grad=True)
        loss(z, torch.tensor([delta, -0.05, 0.04])).backward()
        self.assertEqual(z.grad[0], 0.0)
        self.assertGreater(z.grad[1], 0.0)
        self.assertLess(z.grad[2], 0.0)

    def test_format_tuning_and_replay_order(self):
        data, games = schedule()
        rows, reports = prepare(data, [games[::-1]])
        self.assertEqual([r[0] for r in rows], [False, False, True, True])
        self.assertEqual(reports[0]["follow_changed_pick"], 4)
        self.assertEqual(prepare(data, [games]), (rows, reports))

    def test_disallows_external_or_mismatched_deals(self):
        data, games = schedule()
        for key, val in [
            ("pair", [8, 9]),
            ("pair", [0, 2]),
            ("seed", 17000100),
            ("seat", 0),
            ("probe", 1),
        ]:
            with self.subTest(key=key), self.assertRaises(ValueError):
                bad = deepcopy(games)
                bad[0][key] = val
                prepare(data, [bad])
        with self.assertRaises(ValueError):
            prepare(data, [games, games])
        with self.assertRaises(ValueError):
            prepare(data, [games[:-1]])

    def test_discards_failed_trajectory_but_keeps_matched_roots_before_a_stop(self):
        data, games = schedule()
        games[0]["error"] = "timeout"
        games[1]["stopped"] = "later turn failed"
        rows, report = prepare(data, [games])
        self.assertEqual(len(rows), 3)
        self.assertEqual(report[0]["errors"], 1)
        self.assertEqual(report[0]["stopped"], 1)

    def test_online_search_cannot_label_the_other_seat(self):
        row = dict(
            error=None, seat=0, seed=14100000, search=dict(skips={}, lessons=[lesson()])
        )
        with self.assertRaisesRegex(ValueError, "intervention"):
            search_audit([], [row], {})

    def test_unchanged_search_replays_must_match(self):
        ref = dict(turn=5, winner=0, material=[], error=None, seed=14100000)
        row = dict(ref, winner=1, seat=0, search=dict(skips={}, lessons=[]))
        with self.assertRaisesRegex(ValueError, "diverged"):
            search_audit([ref], [row], {})

    def test_teacher_value_and_frozen_heads_cannot_drift(self):
        old = dict(
            card_priority=dict(columns=[], input=[1]),
            prompts={},
            combat=dict(planner=dict(input=[0]), evaluator=dict(input=[1])),
        )
        new = deepcopy(old)
        new["expert_iteration"] = dict(epochs=dict(priority=8, attack=0))
        new["card_priority"]["input"] = [2]
        verify_update(old, new)
        new["combat"]["evaluator"]["input"] = [2]
        with self.assertRaisesRegex(ValueError, "evaluator"):
            verify_update(old, new)
