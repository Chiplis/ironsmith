import unittest
from jepa_search_vote import Committee, BASE, VERSIONS, choose, replay


def step(index, choice):
    return dict(
        index=index, choice=choice, base=0, turn=1, ask="Priority", observation="a"
    )


class TestVote(unittest.TestCase):
    def test_support_and_precedence(self):
        p = {k: 0 for k in VERSIONS}
        p["segmented"] = 1
        self.assertEqual(choose("supplement", 0, p), 0)
        self.assertEqual(choose("explore", 0, p), 1)
        p["initiative"] = 1
        self.assertEqual(choose("supplement", 0, p), 1)
        self.assertEqual(choose("plurality", 0, p), 0)
        p[BASE] = 2
        self.assertEqual(choose("supplement", 0, p), 2)
        self.assertEqual(choose("corroborate", 0, p), 1)

    def test_same_family(self):
        p = {BASE: 1, "outlook": 1, "segmented": 0}
        self.assertEqual(choose("corroborate", 0, p), 0)
        with self.assertRaises(ValueError):
            choose("supplement", 0, dict(p, winner=0))

    def test_late_divergence(self):
        c = Committee("supplement")
        p = {k: int(k in ("initiative", "route", "segmented")) for k in VERSIONS}
        self.assertEqual(c.step(1, 0, p), 1)
        self.assertEqual(c.active, ("segmented", "initiative", "route"))
        with self.assertRaises(ValueError):
            c.step(2, 0, p)
        self.assertEqual(c.step(2, 0, dict(route=2, initiative=0, segmented=0)), 0)
        self.assertEqual(c.step(4, 0, dict(initiative=3, segmented=4)), 4)
        self.assertEqual(c.active, ("segmented",))

    def test_replay(self):
        seq = {k: [step(0, 1)] for k in VERSIONS}
        seq["segmented"].extend([step(3, 2), step(4, 4)])
        seq["route"].extend([step(3, 2), step(4, 3)])
        self.assertEqual(replay("supplement", seq)["witness"], "segmented")
        self.assertFalse(replay("plurality", seq)["changed"])
        seq["route"][1]["observation"] = "other"
        with self.assertRaises(ValueError):
            replay("supplement", seq)

    def test_bad_prefix(self):
        seq = {k: [] for k in VERSIONS}
        self.assertEqual(replay("supplement", seq)["witness"], BASE)
        seq["initiative"] = [step(3, 1), step(3, 2)]
        with self.assertRaises(ValueError):
            replay("supplement", seq)
