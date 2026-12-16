from jepa_hand_divergence import first
import unittest


def game(choice, obs="same"):
    return dict(
        seed=12,
        seat=0,
        changes=[] if choice == 1 else [dict(index=3, choice=choice)],
        probes=[
            dict(
                index=3,
                chosen=choice,
                choices=[1, 3, 7],
                turn=2,
                ask="Priority",
                observation=obs,
            )
        ],
    )


class TestPrefix(unittest.TestCase):
    def test_same(self):
        self.assertIsNone(first(game(7), game(7)))

    def test_sides(self):
        self.assertEqual(first(game(1), game(3))["overrode"], "uniform")
        self.assertEqual(first(game(3), game(1))["overrode"], "history")
        self.assertEqual(first(game(7), game(3))["overrode"], "both")

    def test_different_menu(self):
        x = game(1)
        x["probes"][0]["choices"].pop()
        self.assertEqual(first(x, game(7))["menu"], "subset")
        x["probes"] = []
        self.assertEqual(first(x, game(7))["menu"], "skipped")

    def test_mismatch(self):
        with self.assertRaises(ValueError):
            first(game(1), game(3, "other"))
        x = game(3)
        x["probes"] = []
        with self.assertRaises(ValueError):
            first(x, game(1))


if __name__ == "__main__":
    unittest.main()
