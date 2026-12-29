"""A follow-up selects only failures with no verified recovery."""
import unittest

from rulings_followup import outstanding, restrict_plan


class FollowupTests(unittest.TestCase):
    def setUp(self):
        self.case = dict(family="one", scenario="cast", status="failed")
        self.row = dict(id=7, card="A", comment="rule", checks=[
            self.case, dict(self.case, family="two"), dict(self.case, family="control", status="passed")
        ])
        self.verified = dict(self.case, prior="failed", result="passed", card="A", id=7)
        self.job = dict(name="A", cases=[dict(c, id=7, comment="rule") for c in self.row["checks"]])

    def test_recovered_family_does_not_hide_parallel_failure(self):
        pending = outstanding([self.row], [self.verified])
        self.assertEqual(restrict_plan([self.job], pending), [
            dict(name="A", cases=[self.job["cases"][1]])
        ])

    def test_no_credit_for_failed_retry(self):
        pending = outstanding([self.row], [dict(self.verified, result="failed")])
        self.assertEqual(len(pending), 2)

    def test_draft_uses_executable_scenario_without_changing_history(self):
        case = dict(self.case, id=3, family="draftactions", fixture_id=12199,
                    scenario="unsupported:look at the next draft pick", comment="rule")
        job = dict(name="Cogwork Spy", cases=[case])
        row = dict(id=3, card=job["name"], comment="rule", checks=[case])
        pending = outstanding([row], [])
        plan = restrict_plan([job], pending)
        self.assertEqual(plan[0]["cases"][0]["scenario"], "spy")
        self.assertTrue(case["scenario"].startswith("unsupported:"))
        self.assertIn((3, "draftactions", case["scenario"]), pending)

    def test_rejects_wrong_card_and_duplicate_results(self):
        for results in ([dict(self.verified, card="B")], [self.verified, self.verified]):
            with self.assertRaises(ValueError):
                outstanding([self.row], results)

    def test_requires_complete_unique_unchanged_plan(self):
        pending = outstanding([self.row], [])
        for jobs in ([], [self.job, self.job], [dict(self.job, name="B")],
                     [dict(self.job, cases=[dict(self.job["cases"][0], comment="old")])]):
            with self.assertRaises(ValueError):
                restrict_plan(jobs, pending)
