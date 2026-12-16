"""The timing rule sees only legal actions and the acting seat's current view."""

import unittest
from unittest.mock import patch
from jepa_hold import Hold, instant
from jepa_recurrence import retry, summary
from jepa_hold_panel import valid, isolate, summarize


class TestHold(unittest.TestCase):
    def setUp(self):
        self.h = Hold(0, 42, 6)
        self.opts = (("pass", 0), ("cast", 42), ("cast", 43))
        self.row = dict(actor=0, turn=5, ask="Priority", base=1, x="00")
        self.case = dict(
            seed=1,
            turn=5,
            old="cast",
            duplicate=False,
            new="pass",
            card=42,
            reply=False,
            phase=4,
            retry=dict(offset=2, phase=10, reply=False, can_pass=True, observation="b"),
            job=0,
            index=2,
            base=1,
            other=0,
            observation="a",
            seat=0,
            original=0,
            alternative=1,
            same=False,
        )

    def test_memory(self):
        self.assertEqual(self.h.select(self.opts, 1, 4, False, True), (0, self.h))
        self.assertEqual(self.h.select(self.opts, 1, 2, False, False), (0, self.h))
        self.assertEqual(self.h.select(self.opts, 2, 2, False, False), (2, self.h))
        for phase, reply, own in [
            (10, True, True),
            (7, False, True),
            (6, False, False),
            (11, False, False),
        ]:
            self.assertEqual(self.h.select(self.opts, 1, phase, reply, own), (1, None))
        self.assertEqual(self.h.select(self.opts[1:], 0, 4, False, True), (0, None))
        self.assertEqual(self.h.choose(dict(self.row, turn=7)), (1, None))
        self.assertEqual(self.h.choose(dict(self.row, ask="ChooseTarget")), (1, self.h))

    def test_same_turn_only(self):
        b = dict(rows=[self.row, dict(self.row, actor=1), dict(self.row, turn=6)])
        self.assertIsNone(retry(b, ("cast", 42)))
        b["rows"].insert(2, self.row)
        with patch("jepa_recurrence.priority", return_value=(self.opts, 10, False)):
            self.assertEqual(retry(b, ("cast", 42))["offset"], 2)
            self.assertIsNone(retry(b, ("cast", 43)))
            self.assertIsNone(retry(b, ("activate", 42)))

    def test_visible_and_named(self):
        for field in ["truth", "seed", "winner", "sampled_opponent", "outcome"]:
            with self.assertRaises(ValueError):
                self.h.choose(dict(self.row, **{field: 1}))
        with self.assertRaises(ValueError):
            self.h.choose(dict(self.row, actor=1))
        with patch("jepa_hold.priority", return_value=(self.opts, 4, False)), patch(
            "jepa_hold.active", return_value=True
        ):
            self.assertEqual(Hold.begin(self.row, {42: "Type: Instant"}), (self.h, 0))
            with self.assertRaises(ValueError):
                Hold.begin(self.row, {42: "Type: Sorcery"})
        self.assertFalse(instant("Type: Land\nYou may cast Instant cards."))

    def test_without_outcome_selection(self):
        a = self.case
        b = dict(a, original=1, alternative=1)
        self.assertEqual(isolate(a, [2, 1]), isolate(b, [2, 1]))
        self.assertTrue(valid(a, {42: "Type: Instant"}))
        self.assertTrue(valid(b, {42: "Type: Instant"}))
        self.assertFalse(valid(dict(a, reply=True), {42: "Type: Instant"}))
        self.assertFalse(valid(dict(a, phase=7), {42: "Type: Instant"}))
        self.assertFalse(valid(dict(a, retry=None), {42: "Type: Instant"}))
        self.assertNotIn("alternative", isolate(a, [2, 1]))
        self.assertEqual(summary([a, b])["possible"]["changed"], 1)

    def test_correlated_deals(self):
        r = summarize(
            [
                dict(seed=1, seat=0, pair=[3, 7], index=0),
                dict(seed=2, seat=0, pair=[7, 3], index=1),
            ],
            [dict(winner=0), dict(error="unknown")],
            {(1, 0): (0, 1), (2, 1): (0, 0)},
        )
        self.assertEqual(
            (r["gained"], r["lost"], r["errors"], r["matchups"]), (1, 1, 1, 1)
        )
        self.assertEqual(r["interval95"], [0, 0])
