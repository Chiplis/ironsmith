import unittest
from jepa_land_duels import eligible, summary


class First(unittest.TestCase):
    def test_only_before_departure(self):
        p = dict(index=7, ask="May", choices=[0, 1], chosen=0)
        self.assertTrue(eligible(False, 0, "May", p, 7))
        self.assertFalse(eligible(True, 0, "May", p, 7))
        self.assertFalse(eligible(False, 0, "May", p, 8))
        self.assertFalse(eligible(False, 0, "May", None, 7))
        self.assertFalse(eligible(False, 0, "May", p | dict(chosen=1), 7))
        self.assertFalse(eligible(False, 1, "May", p, 7))
        self.assertFalse(eligible(False, 0, "Priority", p, 7))

    def test_paired(self):
        game = [
            dict(
                deal=i,
                seat=s,
                control=s,
                land=1 - s if i == 1 else s,
                error=False,
                replay=i == 1,
            )
            for i in range(48)
            for s in range(2)
        ]
        r = summary(game)
        self.assertEqual(r["gained"], 1)
        self.assertEqual(r["lost"], 1)
        self.assertEqual(r["interval95"], [0.0, 0.0])
        with self.assertRaises(ValueError):
            summary(game[:-1])
