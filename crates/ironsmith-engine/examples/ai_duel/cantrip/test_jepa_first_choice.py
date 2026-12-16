import unittest
from jepa_first_choice import ARMS, Pilot, choose, dispatch, compare


def step(j, m, base=0):
    return dict(index=j, base=base, choice=m, turn=1, ask="May", observation="live")


class TestChoice(unittest.TestCase):
    def test_agreement(self):
        x = dict(resources=0, jepa=1, control=1)
        self.assertEqual(choose("agree", 0, x), "jepa")
        self.assertEqual(choose("agree_control", 0, x), "control")
        self.assertEqual(choose("agree", 1, x), "resources")
        self.assertEqual(choose("majority", 1, x), "jepa")
        self.assertEqual(choose("agree", 0, dict(x, control=2)), "resources")
        with self.assertRaises(ValueError):
            choose("agree", 0, dict(x, winner=1))

    def test_cannot_reintroduce_dropped_player(self):
        p = Pilot("agree")
        self.assertEqual(p.act(1, 1, {k: 0 for k in ARMS}), 0)
        self.assertIsNone(p.event)
        self.assertEqual(p.act(5, 0, dict(resources=0, jepa=1, control=1)), 1)
        self.assertEqual(p.act(9, 1, dict(jepa=0)), 0)
        self.assertEqual(p.event["index"], 5)
        with self.assertRaises(ValueError):
            p.act(11, 1, dict(resources=1))

    def test_skip_teacher(self):
        x = dict(
            resources=[step(9, 1)], jepa=[step(4, 1), step(9, 2)], control=[step(4, 1)]
        )
        now = dispatch("agree", x)
        self.assertEqual((now["index"], now["chosen"]), (4, "jepa"))
        self.assertEqual(dispatch("agree", dict(x, resources=[step(10, 3)])), now)
        self.assertEqual(
            dispatch("agree", dict(x, resources=[step(3, 1)]))["chosen"], "resources"
        )

    def test_identical_and_malformed(self):
        x = {k: [step(0, 1)] for k in ARMS}
        self.assertIsNone(dispatch("agree", x)["index"])
        with self.assertRaises(ValueError):
            dispatch("agree", dict(x, jepa=[dict(step(0, 2), observation="other")]))
        with self.assertRaises(ValueError):
            dispatch("agree", dict(x, jepa=[step(0, 1), step(0, 1)]))

    def test_seats(self):
        q = compare([1, 0] * 48, [0, 1] * 48)
        self.assertEqual(q["gained"], 48)
        self.assertEqual(q["interval95"], [0, 0])
        with self.assertRaises(ValueError):
            compare([0] * 94, [0] * 94)
