"""Same-turn plans require multiple independent draws and the exact follow-up."""

from unittest.mock import Mock, patch
import unittest
from jepa_finish import propose, follow, lines
from jepa_compound_check import classify


def row(tag=1):
    return dict(
        actor=0,
        turn=5,
        ask="ChooseTarget",
        base=0,
        x=bytes([4, 0, 0, 1, 2, 0, tag]).hex(),
    )


def arms(tag=1, winner=0):
    loss = dict(winner=1, turn=5)
    return [
        dict(picks=[], states=[loss], next=None),
        dict(picks=[1], states=[loss, dict(winner=winner, turn=5)], next=row(tag)),
    ]


def probe(*attempts):
    h = Mock()
    h.ask.side_effect = attempts
    with patch("jepa_finish.menu", return_value=[0, 1]):
        return propose(h, dict(row(), ask="Priority"))


class FinishTest(unittest.TestCase):
    def test_exact_plan(self):
        p = probe(arms(), arms())
        self.assertEqual(p["pick"]["first"], 1)
        self.assertEqual(follow(p, row()), 1)
        self.assertEqual(len({r["salt"] for r in p["trials"]}), 2)
        for other in (
            row(2),
            dict(row(), turn=6),
            dict(row(), base=1),
            dict(row(), actor=1),
            dict(row(), ask="May"),
        ):
            self.assertIsNone(follow(p, other))

    def test_rejection(self):
        self.assertIsNone(probe(arms(), arms(2))["pick"])
        self.assertIsNone(probe(arms(), arms(winner=None))["pick"])
        self.assertIsNone(probe(arms(), *([dict(error="missing")] * 3))["pick"])
        good = arms()
        good[0]["states"][0] = dict(winner=0, turn=5)
        self.assertIsNone(probe(good)["pick"])

    def test_direct(self):
        good = arms()
        good[1]["states"][0] = dict(winner=0, turn=5)
        self.assertEqual(probe(good, good)["pick"], dict(first=1, second=None))

    def test_illegal(self):
        with self.assertRaises(ValueError):
            propose(None, dict(row(), truth=True))
        bad = arms()
        bad[1]["next"]["actor"] = 1
        with self.assertRaises(ValueError):
            lines(bad, [0, 1], 0, 5)
        bad = arms()
        bad[1]["states"][1]["turn"] = 6
        with self.assertRaises(ValueError):
            lines(bad, [0, 1], 0, 5)

    def test_no_credit_unfinished(self):
        self.assertEqual(classify(dict(turn=4), dict(winner=0), 0), "unfinished")
        self.assertEqual(classify(dict(winner=1), dict(winner=0), 0), "rescue")
        self.assertEqual(classify(dict(winner=0), dict(winner=1), 0), "harm")


if __name__ == "__main__":
    unittest.main()
