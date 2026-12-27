import json
import tempfile
import unittest
from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path

import rulings_pilot as pilot


class PilotTests(unittest.TestCase):
    def test_frozen_manifest(self):
        self.assertEqual(len(pilot.load_cases()), 500)

    def test_complex_manifest_without_pilot_overlap(self):
        self.assertEqual(len(pilot.load_cases(complex_suite=True)), 500)

    def test_incomplete_and_failing_runs(self):
        cases = {"life::r1": {"id": 1}, "life::r2": {"id": 2}}
        with tempfile.TemporaryDirectory() as folder, redirect_stdout(StringIO()):
            out = Path(folder) / "results.jsonl"
            first = "test life::r1 ... ok\n"
            for status in ["missing", "ignored", "FAILED", "ok"]:
                log = first
                if status != "missing":
                    log += f"test life::r2 ... {status}\n"
                self.assertEqual(pilot.results(cases, log, out), status == "ok")
                self.assertEqual(list(pilot.iter_cards(out))[1]["status"], status)
            with self.assertRaises(ValueError):
                pilot.results(cases, first + first, out)
            with self.assertRaises(ValueError):
                pilot.results(cases, "test land::r1 ... ok", out)

    def test_failure_diagnostic(self):
        log = ("test copy::r1 ... FAILED\n\nfailures:\n\n"
               "---- copy::r1 stdout ----\nwrong power\n\nfailures:\n    copy::r1\n")
        with tempfile.TemporaryDirectory() as folder, redirect_stdout(StringIO()):
            out = Path(folder) / "report.jsonl"
            self.assertFalse(pilot.results({"copy::r1": {"id": 1}}, log, out))
            self.assertEqual(json.loads(out.read_text())["diagnostic"], "wrong power")

    def test_source_drift(self):
        with tempfile.TemporaryDirectory() as folder:
            catalog = Path(folder) / "cards.json"
            snapshot = Path(folder) / "rulings.jsonl"
            card = dict(name="Sample", oracle_id="1", type_line="Instant", oracle_text="Draw a card.")
            catalog.write_text(json.dumps([card]))
            row = dict(source="wotc", oracle_id="1", comment="A", published_at="2026-01-01",
                       card="Sample", name="Sample", block="Type: Instant\nDraw a card.")
            snapshot.write_text(json.dumps(row))
            cases = {"life::r1": row}
            pilot.check_sources(cases, snapshot, catalog)
            row["comment"] = "B"
            with self.assertRaisesRegex(ValueError, "ruling removed or modified"):
                pilot.check_sources(cases, snapshot, catalog)
            row["block"] = "Type: Sorcery"
            with self.assertRaisesRegex(ValueError, "compiler input changed"):
                pilot.check_sources(cases, snapshot, catalog)
