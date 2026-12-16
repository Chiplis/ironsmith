"""Offline replay must isolate the failed decision and preserve its visible history."""

import unittest
from unittest.mock import Mock

from jepa_missed import classify, missed, replay, summarize
from jepa_worlds import fingerprint


class MissedTests(unittest.TestCase):
    def setUp(self):
        self.rows = [
            dict(actor=1, turn=i + 1, ask="Priority", base=0, x=f"0400000{i}0300")
            for i in range(3)
        ]
        changes = [
            dict(
                index=i,
                base=0,
                choice=1,
                turn=i + 1,
                ask="Priority",
                observation=fingerprint(self.rows[i]),
            )
            for i in (0, 2)
        ]
        self.probe = dict(
            index=1,
            turn=2,
            ask="Priority",
            choices=[0, 2],
            chosen=0,
            names=["Pass", "CastSpell"],
            observation=fingerprint(self.rows[1]),
            trials=[dict(error="prefix invalidated")],
        )
        self.data = dict(seat=1, seed=137, changes=changes, probes=[self.probe])

    def test_only_unsampled_decisions(self):
        self.data["probes"].extend(
            [
                dict(trials=[]),
                dict(
                    trials=[
                        dict(error="sample changed observation"),
                        dict(values=[0, 1]),
                    ]
                ),
            ]
        )
        self.assertEqual(list(missed(self.data)), [self.probe])
        self.probe["chosen"] = 2
        with self.assertRaises(ValueError):
            list(missed(self.data))

    def test_same_prefix_and_no_subsequent_overrides(self):
        for choice in (0, 2):
            host = Mock()
            host.ask.side_effect = [*self.rows, dict(winner=1)]
            self.assertEqual(
                replay(host, self.data, self.probe, choice), dict(winner=1)
            )
            self.assertEqual(
                [call.args for call in host.ask.call_args_list],
                [("start", 137, 2), ("finish", 1), ("play", choice), ("play", 0)],
            )

    def test_divergence_rejected_before_using_choices(self):
        for i, change in [
            (0, dict(actor=0)),
            (1, dict(base=1)),
            (1, dict(x="0400000f0300")),
        ]:
            host = Mock()
            rows = self.rows.copy()
            rows[i] = dict(rows[i], **change)
            host.ask.side_effect = rows
            with self.assertRaisesRegex(ValueError, "mismatched decision"):
                replay(host, self.data, self.probe, 2)
        host = Mock()
        host.ask.side_effect = [self.rows[0], dict(winner=0)]
        with self.assertRaisesRegex(ValueError, "failed to reach"):
            replay(host, self.data, self.probe, 0)

    def test_counts_outcomes_separately_from_opportunities(self):
        self.assertEqual(classify(0, dict(winner=1), dict(winner=0)), "rescue")
        self.assertEqual(classify(0, dict(winner=0), dict(winner=None)), "harm")
        self.assertEqual(classify(0, dict(error="bad"), dict(winner=0)), "unavailable")
        self.assertEqual(classify(0, dict(winner=0), dict(error="bad")), "unavailable")
        group = [
            dict(deal=3, seat=seat, index=i, ask="May", result="rescue")
            for seat, i in [(0, 3), (0, 3), (0, 4), (1, 4)]
        ]
        report = summarize(group)
        self.assertEqual(
            report["rescue"], dict(deals=1, games=2, decisions=3, by_prompt=dict(May=4))
        )
        self.assertEqual(report["harm"]["deals"], 0)
