import unittest
from jepa_trick_line import purpose, reserve, choose


class Trick(unittest.TestCase):
    def test_types(self):
        p = "type: instant\ntarget creature gets +2/+2 until end of turn."
        self.assertEqual(purpose(p), "power")
        self.assertEqual(purpose(p + " if you cast it during your main phase"), "main")
        self.assertEqual(purpose(p + " it gains hexproof."), "guard")
        self.assertEqual(purpose(p + " draw a card."), "")
        self.assertEqual(
            purpose(
                "type: instant\nchoose one — target creature gets +1/+1 until end of turn."
            ),
            "",
        )
        self.assertEqual(purpose(p.replace("instant", "sorcery")), "")

    def test_windows(self):
        for phase in (6, 7):
            self.assertIsNone(
                reserve("power", phase, True, False, True, True, [], [], 0)
            )
        self.assertIsNone(reserve("guard", 1, False, True, True, False, [], [], 0))
        self.assertIsNone(reserve("main", 4, True, False, True, False, [], [], 0))
        self.assertEqual(
            reserve("power", 2, True, False, True, False, [], [], 0), (0, "reserve")
        )

    def test_develop(self):
        self.assertEqual(
            reserve("power", 4, True, False, True, False, [2], [(1, 4)], 0), (2, "land")
        )
        self.assertEqual(
            reserve("guard", 4, True, False, True, False, [], [(1, 4), (3, 5)], 0),
            (3, "deploy"),
        )
        self.assertIsNone(
            reserve("power", 4, True, False, True, False, [2], [(1, 4)], None)
        )

    def test_labels(self):
        for key in ("truth", "outcome", "seed", "pair", "winner", "sampled_opponent"):
            with self.assertRaises(ValueError):
                choose(dict(actor=0, turn=1, ask="Priority", base=1, x="", **{key: 1}))


if __name__ == "__main__":
    unittest.main()
