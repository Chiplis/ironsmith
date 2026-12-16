import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from venture_panel import check_variant, paired, requests, schedule


def records():
    return [
        dict(
            seed=seed,
            seat=seat,
            probe=probe,
            pair=[3, 7],
            winner=(0 if seat == 2 else seat),
            error=None,
            events=[{}, {}],
            cycle_breaks=0,
            discarded_plans=0,
        )
        for seed, seat, probe in requests([308, 309])
    ]


class VenturePanelTest(unittest.TestCase):
    def test_count_pilot_by_seed_and_match_guard_by_arm(self):
        rows = records()
        rows[2]["cycle_breaks"] = 2
        rows[3]["events"][1]["venture_cast"] = 23
        a, b = list(paired(7, [308, 309], rows))
        self.assertEqual(a[0], 0)
        self.assertEqual(b[0], 1)
        self.assertEqual((a[1]["old"], a[1]["new"]), (1, 1))
        self.assertEqual((b[1]["old"], b[1]["new"]), (0, 1))
        self.assertEqual(
            (b[1]["gain"], b[1]["clean_gain"], b[1]["won_long"]), (1, 0, 1)
        )
        self.assertEqual(b[1]["guarded_old"], 1)

    def test_incomplete_or_mislabeled_pair_fails(self):
        for change in [
            dict(winner=None),
            dict(error="timeout"),
            dict(pair=[7, 3]),
            dict(seed=310),
            dict(seat=1),
            dict(probe=1),
            dict(events=[{}, {"venture_cast": 1}]),
            dict(events=[{"mulligans": 1}, {}]),
        ]:
            with self.subTest(change=change), self.assertRaises(ValueError):
                rows = records()
                rows[0].update(change)
                list(paired(7, [308, 309], rows))
        with self.assertRaises(ValueError):
            list(paired(7, [308, 309], records()[:-1]))

    def test_validation_pilot_and_schedule_are_frozen(self):
        decks = [
            dict(format="legacy", main={str(i): 60}, split="test", id=str(i))
            for i in range(21)
        ]
        decks[3].update(
            id="mtgtop8-91147-892294",
            main={"Aluren": 4, "Acererak the Archlich": 4, "Forest": 52},
        )
        jobs = schedule(decks, 1)
        self.assertEqual(len(jobs), 20)
        self.assertEqual(len({s for i, seeds in jobs for s in seeds}), 160)
        for i, seeds in jobs:
            self.assertNotEqual(i, 3)
            self.assertEqual(sum(s % 2 for s in seeds), 4)
        with self.assertRaises(ValueError):
            schedule(decks, 0)
        decks[18] = decks[1]
        with self.assertRaises(ValueError):
            schedule(decks, 1)

    def test_only_version_and_venture_may_change(self):
        with TemporaryDirectory() as folder:
            old, new = [Path(folder) / name for name in ("old", "new")]
            base = dict(outcome_version=73, opening="london-v1")
            old.write_text(json.dumps(base))
            candidate = dict(base, outcome_version=76, venture="drain-v1")
            new.write_text(json.dumps(candidate))
            check_variant(old, new)
            new.write_text(json.dumps(dict(candidate, opening=None)))
            with self.assertRaises(ValueError):
                check_variant(old, new)
