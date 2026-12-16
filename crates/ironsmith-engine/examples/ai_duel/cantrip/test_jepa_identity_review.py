import unittest
from types import SimpleNamespace
from unittest.mock import patch

from jepa_features import PASS
from jepa_identity_review import Review, START, candidates, prove, select
from jepa_identity_duels import summarize
from jepa_path_player import sample_rng


class IdentityReviewTests(unittest.TestCase):
    def test_duplicate_land_names(self):
        self.assertEqual(
            select([0] * 6, [1, 1, 1, 1, 2, 1], [3, 2, 3, 8, 7, 2], 1, 1),
            ("land", [0, 3]),
        )

    def test_same_card_different_activations(self):
        self.assertEqual(
            select([0, PASS, 0, 0, 0, 0], [3, 0, 2, 3, 3, 3], [9] * 6, 1, START),
            ("activate", [0, 3, 4]),
        )

    def test_early_pass(self):
        self.assertEqual(select([PASS, 0], [0, 3], [0, 2], 0, START - 1), (None, []))

    def test_reject_hidden(self):
        for k in ("seed", "truth", "winner", "sampled_opponent", "label"):
            with self.assertRaises(ValueError):
                candidates({k: 1})

    def test_protect_main_action(self):
        main = SimpleNamespace(seat=0, probes=[], cost={}, decide=lambda *args: 2)
        p = Review(main, None, None)
        with patch("jepa_identity_review.available", return_value=True):
            self.assertEqual(
                p.decide(
                    None, dict(actor=0, turn=4, base=0, x="", ask="Priority"), None, 4
                ),
                2,
            )
        self.assertFalse(p.extra)

    def test_symmetric_second_draw(self):
        rng = sample_rng("abc")
        p = dict(observation="abc", choices=[0, 2], trials=[], chosen=2)
        for diff in (0.004, 0.07):
            values = [0.2, 0.2 + diff]
            p["trials"].append(
                dict(salt=rng.getrandbits(56), trace=values, values=values)
            )
        with patch("jepa_identity_review.forecast", side_effect=lambda t, *args: t):
            prove(p, None)
            p["trials"].pop()
            p["chosen"] = 0
            with self.assertRaises(ValueError):
                prove(p, None)

    def test_failure(self):
        rng = sample_rng("x")
        p = dict(
            observation="x",
            choices=[0, 1],
            trials=[dict(salt=rng.getrandbits(56), error="revealed hand")],
            chosen=0,
        )
        prove(p, None)
        p["trials"][0]["salt"] += 1
        with self.assertRaises(ValueError):
            prove(p, None)

    def test_paired_report(self):
        rows = [
            dict(
                deal=i,
                seat=s,
                format="example",
                control=dict(win=1 - s, error=False),
                review=dict(win=1 - s or int(i == 2), error=False),
                spent={"land": 1},
                cpu=1,
                replay_cpu=2,
            )
            for i in range(48)
            for s in (0, 1)
        ]
        out = summarize(rows)
        self.assertEqual(out["outcomes"]["review"]["wins"], 49)
        self.assertEqual(out["primary"]["net"], 1)
        self.assertEqual(out["combined_cpu"], 288)
        with self.assertRaises(ValueError):
            summarize(rows[:-1])
        rows[0]["review"]["error"] = True
        with self.assertRaises(ValueError):
            summarize(rows)
