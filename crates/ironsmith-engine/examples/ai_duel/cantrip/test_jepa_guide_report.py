import unittest, json
from jepa_guide_legacy import extract
from jepa_guide_report import check_pair


class Legacy(unittest.TestCase):
    def test_unique_schedule_record(self):
        g = dict(seed=11, pair=[1, 25], file="sample.json")
        row = dict(seed=11, seat=1)
        check_pair(g, 1, row, row)
        check_pair(g, 1, row, dict(row, matchup=g))
        for bad in (
            dict(row, matchup=dict(g, pair=[25, 1])),
            dict(row, seat=0),
            dict(row, seed=10),
        ):
            with self.assertRaises(ValueError):
                check_pair(g, 1, bad, bad)

    def test_exact_reports(self):
        records = [
            dict(
                config=h,
                split="validation",
                games=118,
                native_replays=118,
                outcomes=dict(wins=70, losses=48),
            )
            for h in ["first", "second"]
        ]
        text = "\n".join(
            [json.dumps(x) for x in records]
            + [
                "Traceback (most recent call last):",
                ' File "v107/jepa_guide_report.py"',
                ' a["matchup"] != b["matchup"]',
                "KeyError: 'matchup'",
            ]
        )
        expected = ["first", "second"]
        self.assertEqual(extract(text, expected), records)
        for s in (
            text.replace("matchup", "seed"),
            text.replace("second", "first"),
            text.split("\n", 1)[1],
            text.replace("118", "117"),
            text.replace("validation", "confirm"),
            text + "\nnoise",
        ):
            with self.assertRaises(ValueError):
                extract(s, expected)
