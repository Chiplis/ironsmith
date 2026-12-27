import gzip
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import sync_rulings as rulings


class RulingsTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.cards = Path(tmp.name) / "cards.json"
        self.source = Path(tmp.name) / "rulings.jsonl.gz"
        self.out = Path(tmp.name) / "out.jsonl"
        self.changes = Path(tmp.name) / "changes.jsonl"
        self.cards.write_text(json.dumps([
            {"oracle_id": "1", "name": "Zebra"},
            {"oracle_id": "2", "name": "Ant"},
            {"name": "Ant // Ant", "card_faces": [{"oracle_id": "2"}]},
        ]))
        self.row = dict(oracle_id="2", source="wotc", published_at="2026-01-01", comment="Tést")

    def write(self, *rows):
        with gzip.open(self.source, "wt", encoding="utf-8") as f:
            for row in rows:
                print(json.dumps(row), file=f)

    def sync(self):
        return rulings.sync(self.cards, self.source, self.out, self.changes)

    def test_catalog_join_and_stable_order(self):
        self.write(
            dict(self.row, oracle_id="3"), dict(self.row, oracle_id="1"),
            dict(self.row, source="scryfall"), self.row, self.row,
        )
        self.assertEqual(self.sync(), dict(rows=3, matched=2, added=3, removed=0, changed=0))
        rows = list(rulings.iter_cards(self.out))
        self.assertEqual([r["card"] for r in rows], ["Ant", "Zebra", None])
        self.assertEqual(rows[0], dict(
            self.row, card="Ant", source_rows=2, reversible_cards=["Ant // Ant"]
        ))
        self.assertEqual(self.sync()["added"], 0)
        self.assertEqual(self.changes.read_text(), "")

    def test_reports_revisions_and_multiplicity_changes(self):
        self.write(self.row, dict(self.row, comment="Old"))
        self.sync()
        self.write(self.row, self.row, dict(self.row, comment="New"))
        self.assertEqual(self.sync(), dict(rows=2, matched=2, added=1, removed=1, changed=1))
        changes = {r["status"]: r for r in rulings.iter_cards(self.changes)}
        self.assertEqual(changes["added"]["new"]["comment"], "New")
        self.assertEqual(changes["removed"]["old"]["comment"], "Old")
        self.assertEqual(changes["changed"]["new"]["source_rows"], 2)

    def test_no_clobber_when_invalid(self):
        self.write(self.row)
        self.sync()
        original = self.out.read_bytes()
        self.write(dict(self.row, source="scryfall"))
        with self.assertRaises(ValueError):
            self.sync()
        self.assertEqual(self.out.read_bytes(), original)
        with self.assertRaises(ValueError):
            rulings.sync(self.cards, self.source, self.cards)

    def test_live_metadata_download_with_legacy_array(self):
        uri = "https://data.scryfall.io/rulings/example.json"
        args = ["sync_rulings.py", "--cards", str(self.cards), "--out", str(self.out)]
        metadata = {"type": "rulings", "download_uri": uri}
        with (
            patch("sys.argv", args),
            patch.object(rulings, "fetch_json", return_value=metadata) as fetch,
            patch.object(rulings, "download_file") as download,
        ):
            download.side_effect = lambda url, path: path.write_text(json.dumps([self.row]))
            rulings.main()
            fetch.assert_called_once_with(rulings.BULK_DATA_URL)
            self.assertEqual(download.call_args.args[0], uri)
            self.assertEqual(json.loads(self.out.read_text())["card"], "Ant")


if __name__ == "__main__":
    unittest.main()
