"""Coverage accounting must never turn missing results into passes."""
import unittest
import json
from pathlib import Path
from tempfile import TemporaryDirectory
from rulings_browser import write_browser
from rulings_corpus import fixture_key, reconcile, reference_ids
from rulings_report import card_index, failure_groups, scope, status, summarize
from rulings_replay import compare, key, select_failures
from ruling_notes import non_gameplay, source_issue


class CoverageTests(unittest.TestCase):
    def setUp(self):
        self.check = dict(family="example", scenario="case", status="missing")
        self.row = dict(oracle_id="a", card="A", checks=[self.check])
        self.result = dict(self.check, id=1, status="passed")

    def test_offline_index_retains_diagnostic_without_active_markup(self):
        check = dict(self.check, status="failed", scope="shared",
                     diagnostic="</script><script>bad()</script>")
        row = dict(self.row, id=7, checks=[check, self.result], published_at="2021-01-01",
                   comment="Example")
        with TemporaryDirectory() as temp:
            write_browser(Path(temp), [row], Path(temp))
            page = (Path(temp) / "checks.html").read_text()
        self.assertEqual(page.count("</script>"), 1)
        data, _ = json.JSONDecoder().raw_decode(page.split("const [data,notes]=", 1)[1])
        self.assertEqual(len(data[0]), 1)
        self.assertEqual(data[0][0][6:8], ["Shared", check["diagnostic"]])

    def test_old_transform_rule_only_when_that_assertion_is_reached(self):
        check = dict(self.check, family="beecha", scenario="second", status="failed")
        row = dict(self.row, status="failed", checks=[check])
        self.assertEqual(summarize([row])["historical_only_failures"], 0)
        check["diagnostic"] = "historical Back from the Brink transform restriction"
        self.assertEqual(summarize([row])["historical_only_failures"], 1)

    def test_no_result(self):
        reconcile({1: self.row}, [])
        self.assertEqual(self.row["status"], "missing")
        self.assertEqual(summarize([self.row])["cards_with_observations"], 0)

    def test_card_index_retains_missing_and_repeated_comments(self):
        rows = [
            dict(self.row, id=1, status="passed", checks=[dict(self.result, subject_accessed=False)]),
            dict(self.row, id=2, status="missing"),
            dict(self.row, id=3, oracle_id="b", card="B", status="unassigned", checks=[]),
            dict(self.row, id=4, oracle_id="c", card=None, status="outside_catalog", checks=[]),
        ]
        a, b = card_index(rows)
        self.assertEqual(a["outcomes"], {"passed": [1], "missing": [2]})
        self.assertEqual(a["shared_only"], [1])
        self.assertEqual(b["outcomes"], {"unassigned": [3]})

    def test_fixture_reordering(self):
        row = dict(oracle_id="a", published_at="2020-01-01", comment="Example", id=12)
        key = fixture_key(row)
        self.assertEqual(key, fixture_key(dict(row, id=13)))
        for field in ("oracle_id", "published_at", "comment"):
            self.assertNotEqual(key, fixture_key(dict(row, **{field: "different"})))
        self.assertEqual(len(reference_ids()), 80829)

    def test_group_repeated_failures(self):
        check = dict(self.result, status="failed", diagnostic="condition\nexpected 1")
        rows = [dict(self.row, id=i, checks=[check]) for i in (3, 9)]
        group, = failure_groups(rows)
        self.assertEqual(group["ids"], [3, 9])
        self.assertEqual(group["diagnostic"], "condition")

    def test_evidence(self):
        self.assertEqual(scope(self.result), "unclassified")
        self.assertEqual(scope(dict(self.result, family="physicalcard")), "control")
        self.assertEqual(scope(dict(self.result, scenario="control:spell", subject_accessed=True)), "subject_read")
        self.assertEqual(scope(dict(self.result, subject_accessed=False)), "shared")
        self.assertEqual(scope(dict(self.result, subject_accessed=True)), "subject_read")
        shared = dict(self.result, scenario="shared:example", subject_accessed=True)
        self.assertEqual(scope(shared), "shared")
        self.assertEqual(scope(dict(shared, status="missing")), "incomplete")
        with self.assertRaises(ValueError):
            status([dict(self.result, status="skipped")])

    def test_conflict_does_not_hide_other_failures(self):
        old = dict(self.result, family="modal", scenario="no-transform", status="failed")
        other = dict(self.result, status="failed")
        row = dict(self.row, status="failed", checks=[old, self.result])
        self.assertEqual(summarize([row])["historical_only_failures"], 1)
        row["checks"].append(other)
        result = summarize([row])
        self.assertEqual(result["historical_only_failures"], 0)
        self.assertEqual(result["rows"]["failed"], 1)

    def test_notes_require_exact_match(self):
        note = "Whatever you do, don't eat the delicious cards."
        self.assertTrue(non_gameplay(dict(comment=note)))
        self.assertFalse(non_gameplay(dict(comment=note + " You gain 1 life.")))
        self.assertTrue(source_issue(dict(comment=" ")))

    def test_duplicate_results_rejected(self):
        with self.assertRaises(ValueError):
            reconcile({1: self.row}, [self.result, self.result])

    def test_status_requires_all_checks(self):
        for outcome in ("failed", "fixture_error", "missing", "unsupported"):
            other = dict(family="different", scenario="second", status=outcome)
            self.assertEqual(status([self.result, other]), outcome)
        self.assertEqual(status([]), "unassigned")
        self.assertEqual(status([self.result]), "passed")

    def test_multiple_rulings_same_card(self):
        reconcile({1: self.row}, [self.result])
        missing = dict(self.row, status="unassigned", checks=[])
        covered = dict(self.row, oracle_id="b", card="B", status="failed")
        summary = summarize([self.row, missing, covered])
        self.assertEqual(summary["catalog_cards"], 2)
        self.assertEqual(summary["cards_with_observations"], 2)
        self.assertEqual(summary["cards_with_no_unassigned_gameplay_rows"], 1)

    def test_replay_compares_each_failure_once(self):
        original = dict(self.result, status="failed", diagnostic="original")
        failures = {key(original): original}
        same, = compare(failures, [original])
        self.assertTrue(same["identical"])
        changed, = compare(failures, [self.result])
        self.assertFalse(changed["identical"])
        self.assertEqual(changed["status"], "passed")
        for results in ([], [original, original], [dict(original, scenario="other")]):
            with self.assertRaises(ValueError):
                compare(failures, results)

    def test_replay_preserves_jobs_and_reverses_only_failed_cases(self):
        first = dict(self.result, status="failed")
        last = dict(first, id=3)
        passed = dict(self.result, id=2)
        with TemporaryDirectory() as temp:
            run = Path(temp)
            (run / "plan.jsonl").write_text(json.dumps(
                dict(name="Card", cases=[first, passed, last])) + "\n")
            data = run / "observed.jsonl"
            data.write_text(json.dumps(first) + "\n")
            with self.assertRaises(ValueError):
                select_failures(run)
            data.write_text("".join(json.dumps(r) + "\n" for r in (first, last, passed)))
            failures, jobs = select_failures(run)
            self.assertEqual(len(failures), 2)
            self.assertEqual(jobs, [dict(name="Card", cases=[last, first])])
