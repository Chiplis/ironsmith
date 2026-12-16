import unittest
from train_defense import validate, examples


def tree(outcomes):
    return [
        dict(
            branch=b,
            turn=9,
            win=win,
            decisions=[
                dict(kind=0, x=[1] + [0] * 63, turn=i + 1, flip=bool(b & (1 << i)))
                for i in range(2)
            ],
        )
        for b, win in enumerate(outcomes)
    ]


class DefenseTests(unittest.TestCase):
    def test_joint_win_rewards_conditional_followup(self):
        lines = tree([0, 0, 0, 1])
        validate(lines)
        self.assertEqual([y for _, y in examples(lines)], [0.65, 0, 1])

    def test_wait_can_lose_later(self):
        lines = tree([1, 1, 1, 0])
        self.assertEqual([y for _, y in examples(lines)], [0, 0, -1])

    def test_mismatched_sibling_rejected(self):
        for i in range(2):
            lines = tree([1, 0, 0, 1])
            lines[3]["decisions"][i]["x"][7] = 2
            with self.assertRaises(ValueError):
                validate(lines)

    def test_missing_followup_requires_equal_results(self):
        lines = tree([0, 1, 1, 0])
        for b in [0, 2]:
            lines[b]["decisions"].pop()
        with self.assertRaises(ValueError):
            validate(lines)
        lines[2]["win"] = 0
        validate(lines)
        self.assertEqual(len(list(examples(lines))), 2)

    def test_bad_branch_or_partial_result_rejected(self):
        for broken in (tree([0, 1]), tree([0, None, 1, 1]), tree([1, 1, 1, 1])[::-1]):
            with self.assertRaises(ValueError):
                validate(broken)
