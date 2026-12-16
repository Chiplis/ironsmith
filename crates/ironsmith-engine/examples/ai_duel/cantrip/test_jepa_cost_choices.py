import unittest
from jepa_cost_choices import cost, ordered, candidate, CAP


class CostChoices(unittest.TestCase):
    def test_cost_line(self):
        self.assertTrue(cost("Mana cost: {1}{G/P}\nType: Instant"))
        self.assertFalse(cost("Mana cost: {G/P}{G/P}"))
        self.assertFalse(cost("Mana cost: {R}\n{R/P}: Ability"))
        self.assertFalse(cost(""))

    def test_stable_cap(self):
        cases = [
            dict(seed=i, seat=i % 2, index=i * 3, card=k)
            for k in (3, 5)
            for i in range(21)
        ]
        a = ordered(cases)
        self.assertEqual(a, ordered(cases[::-1]))
        self.assertEqual(len(a), 2 * CAP)
        self.assertEqual(sum(x["card"] == 3 for x in a), CAP)

    def test_same_actor(self):
        r = dict(actor=0, ask="Priority", turn=3)
        q = dict(actor=1, ask="ChooseModes", turn=3)
        self.assertIsNone(candidate([r, q], 0, 0, {}))
        self.assertIsNone(candidate([r, dict(q, actor=0, turn=4)], 0, 0, {}))
        self.assertIsNone(candidate([r], 0, 0, {}))


if __name__ == "__main__":
    unittest.main()
