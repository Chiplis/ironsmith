"""Follow-up decisions need two fresh comparisons of the current visible choices."""

from pathlib import Path
import unittest
from unittest.mock import Mock

if Path("v125-64.pt").exists():
    import numpy as np
    from jepa_intent_recheck import compare


@unittest.skipUnless(Path("v125-64.pt").exists(), "requires prepared Cantrip archive")
class Recheck(unittest.TestCase):
    def setUp(self):
        self.host, self.rater = Mock(), Mock()
        self.row = dict(actor=0, base=1, x="0400000002")
        self.host.ask.return_value = [dict(turn=6), dict(turn=6)]
        self.rater.values.return_value = np.array([0.4, 0.45])

    def test_two_matching_samples(self):
        result = compare(self.host, self.rater, self.row, 0)
        self.assertEqual(result["status"], "keep")
        self.assertEqual(len(set(t["salt"] for t in result["samples"])), 2)
        for call in self.host.ask.call_args_list:
            self.assertEqual(call.args[0], "conditioned")
            self.assertEqual(call.args[2:], ([1, 0], 2, {}))
        self.assertEqual(compare(self.host, self.rater, self.row, 0), result)

    def test_disagreement(self):
        self.rater.values.side_effect = [np.array([0.5, 0.48]), np.array([0.5, 0.88])]
        self.assertEqual(
            compare(self.host, self.rater, self.row, 0)["status"], "revert"
        )

    def test_missing_world_is_not_disagreement(self):
        self.host.ask.side_effect = [
            self.host.ask.return_value,
            dict(error="revealed hand"),
        ]
        result = compare(self.host, self.rater, self.row, 0)
        self.assertEqual(result["status"], "unavailable")
        self.assertEqual(self.rater.values.call_count, 1)

    def test_wrong_forecast(self):
        for row, pick in ((self.row, 2), (self.row, 1), (dict(self.row, truth=1), 0)):
            with self.assertRaises(ValueError):
                compare(self.host, self.rater, row, pick)
        self.host.ask.return_value = [{}]
        with self.assertRaises(ValueError):
            compare(self.host, self.rater, self.row, 0)
