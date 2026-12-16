import unittest
from jepa_cost_replay import observe, metrics


class TestChoiceReplay(unittest.TestCase):
    def test_followup(self):
        c = dict(turn=4, seat=1)
        r = dict(turn=4, actor=1, ask="Priority")
        self.assertIsNone(
            observe([dict(r, actor=0), dict(r, turn=5), dict(r, ask="ChooseTarget")], c)
        )
        self.assertIs(observe([dict(r, actor=0), r], c), r)

    def test_paired_subset(self):
        t = dict(next=dict(fewer=False, life=16), end=dict(winner=0))
        a = dict(next=dict(fewer=True, life=14), end=dict(winner=1))
        b = dict(next=None, end=dict(error="stop"))

        def item(u, v):
            return dict(original=u, alternate=v, case=dict(seat=1))

        m = metrics([item(t, a), item(a, a), item(a, b)])
        self.assertEqual(m["matched"], 2)
        self.assertEqual(m["fewer"], dict(alternate=1, both=1))
        self.assertEqual(m["life_difference"], {"-2": 1, "0": 1})
        self.assertEqual([m["gained"], m["lost"]], [1, 1])
        self.assertEqual(m["observed"], dict(original=3, alternate=2))
        self.assertEqual(m["errors"], dict(original=0, alternate=1))


if __name__ == "__main__":
    unittest.main()
