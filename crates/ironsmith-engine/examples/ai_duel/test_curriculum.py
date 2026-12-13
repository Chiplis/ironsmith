"""Curriculum split, paired diagnostics and CR inventory checks."""
import unittest

import cr_inventory as cr
from train_curriculum import metrics, signature

# Synthetic structure covers the two headings and multi-letter rule suffix,
# without embedding the official document in this example.
RULES = """These rules are effective as of Test.
100. General
207. Words
701. Actions
702. Abilities
704. Checks

100. General
100.1. General rule.
207. Words
207.2. Various words.
207.2c The ability words are first, second, and last.
701. Actions
701.1. General.
701.2. Act
702. Abilities
702.1. General.
702.2. Example
702.2a One.
704. Checks
704.5. List.
704.5aa Two.
Glossary
"""


class CurriculumTests(unittest.TestCase):
    def test_new_revision_indexes_without_carrying_over_results(self):
        report, rows = cr.inventory(RULES.encode())
        self.assertFalse(report["reviewed"])
        self.assertEqual(report["kinds"]["ability word"], 3)
        self.assertIn("704.5aa", {row["rule"] for row in rows})
        self.assertFalse(any(row.get("regression") for row in rows))

    def test_reject_missing_duplicate_or_malformed_rules(self):
        for bad in [RULES.replace("702.2.", "702.3."), RULES.replace("704.5aa", "704.5"),
                    RULES.replace("704.5aa", "704.5?"), RULES.replace("207. Words", "", 1)]:
            with self.assertRaises(ValueError):
                cr.inventory(bad.encode())

    def test_paired_diagnostic_requires_disjoint_winners(self):
        def sample(kind, scores, pick):
            return dict(seed=7, lesson=kind, choices=["a", "b", "c"],
                        scores=scores, pick=pick, rows=[[], [], []])
        a = sample("multiple", [4, 4, 1], 1)
        b = sample("trample", [1, 2, 4], 2)
        c = sample("deathtouch", [4, 1, 1], 1)
        data = [a, b, c]
        results = metrics(data, data)
        self.assertEqual(results["all"]["optimal"], 2 / 3)
        self.assertEqual(results["keyword_flips"]["multiple->trample"]["both_correct"], 1)
        self.assertEqual(results["keyword_flips"]["multiple->deathtouch"]["n"], 0)

    def test_return_menu_swaps_are_duplicates(self):
        a, b = [0] * 24, [0] * 24
        a[7], b[7] = 1, 2
        self.assertEqual(signature(dict(lesson="beam", rows=[a, b])),
                         signature(dict(lesson="beam", rows=[b, a])))


if __name__ == "__main__":
    unittest.main()
