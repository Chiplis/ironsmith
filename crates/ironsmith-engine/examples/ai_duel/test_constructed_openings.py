import unittest
from collections import Counter
from constructed_openings import cases, compare, count_lands


class OpeningReferenceTest(unittest.TestCase):
    def test_draws_reproduce_without_looking_at_names_in_reference(self):
        m = {
            "decks": [{"main": {"Forest": 59, "Spell": 1}}],
            "cards": {
                "Forest": "Type: Basic Land — Forest",
                "Spell": "Type: Sorcery\nDestroy target Land",
            },
        }
        a = cases(m, 0, 123, 200)
        self.assertEqual(a, cases(m, 0, 123, 200))
        self.assertEqual(set(a), {"list", "cards", "hands"})
        self.assertNotEqual(a, cases(m, 0, 124, 200))
        self.assertTrue(all(len(h) == 7 and h.count("Spell") <= 1 for h in a["hands"]))
        self.assertEqual(count_lands(a["cards"], ["Forest", "Spell"]), 1)

    def test_visible_bins_and_omitted_bins_have_distinct_denominators(self):
        r = {"size": [300, 400], "land_n": 200, "shown": {"2": 100, "3": 60}}
        z = compare(r, 500, Counter({2: 200, 3: 120, 1: 80}))
        self.assertAlmostEqual(z["rate"], 0.8)
        self.assertAlmostEqual(z["gap"], 0.05)
        self.assertAlmostEqual(z["tv"], 0)
        z = compare(r, 500, Counter({2: 240, 3: 120, 4: 40}))
        self.assertAlmostEqual(z["tv"], 0.10)

    def test_invalid_denominator_cannot_look_like_agreement(self):
        r = {"size": [300, 400], "land_n": 200, "shown": {"1": 100, "2": 101}}
        with self.assertRaises(ValueError):
            compare(r, 10, Counter({1: 10}))
        with self.assertRaises(ValueError):
            compare(r, 10, Counter())
