import json
import tempfile
from pathlib import Path
from unittest import TestCase
from train_horizon import read
from report_horizon import turns, stats


class HorizonTests(TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.f = Path(tmp.name) / "lessons.jsonl"
        self.menu = dict(
            x=[[0, 1] + [0] * 30, [0, 1, 0] + [1] * 29], q=[-100, 31], pick=0
        )
        self.row = dict(
            seed=1, seat=1, kind=1, choice=True, score=-100, winner=0, menus=[self.menu]
        )

    def write(self):
        self.f.write_text(json.dumps(self.row) + "\n")

    def test_forced_scores_and_feature_roles_must_align(self):
        self.write()
        samples, report = read([self.f])
        self.assertEqual(len(samples), 1)
        self.assertEqual(report, dict(deals=1, rollouts=2))
        with self.assertRaises(ValueError):
            read([self.f, self.f])
        self.menu["pick"] = 1
        self.write()
        with self.assertRaises(ValueError):
            read([self.f])
        self.menu["pick"] = 0
        self.menu["x"][0][2] = 1
        self.write()
        with self.assertRaises(ValueError):
            read([self.f])

    def test_no_forced_changes_on_equal_scores(self):
        self.menu["q"] = [-100, -100]
        self.write()
        self.assertFalse(read([self.f])[0])

    def test_suspended_games_have_no_implicit_result(self):
        self.row.update(winner=None, score=43)
        self.write()
        result = turns([self.f])["lessons"]["all"]
        self.assertEqual(
            (result["wins"], result["losses"], result["pending"]), (0, 0, 1)
        )
        other = self.f.with_name("other")
        other.write_text(json.dumps(dict(self.row, seed=4)))
        with self.assertRaises(ValueError):
            turns([self.f, other])

    def test_cannot_pool_different_rivals(self):
        with self.assertRaises(ValueError):
            stats([dict(model="v121", rival=r) for r in ["v120", "v115"]])
