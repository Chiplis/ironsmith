import json
from pathlib import Path
import unittest

from joint_trials import extract, schedule
from diverse import FORMATS


class MatchedTrialTests(unittest.TestCase):
    def test_reserved_pairs_disjoint_and_cover_all_formats(self):
        manifest = Path(__file__).with_name('diverse-lists.jsonl')
        keys = next(x['ids'] for x in map(json.loads, manifest.read_text().splitlines())
                    if x['split'] == 'train')
        decks = [dict(format=k.split('/')[0]) for k in keys]
        seen = set()
        formats = [set(), set()]
        for seed, pair, fmt, valid in schedule(decks):
            self.assertFalse(seed % 2)
            formats[valid].add(fmt)
            for idx in pair:
                self.assertEqual(decks[idx]['format'], fmt)
                self.assertNotIn(idx, seen)
                seen.add(idx)
        self.assertEqual(len(seen), len(keys))
        self.assertEqual(formats, [set(FORMATS)]*2)

    def test_reject_unequal_visits_or_wrong_deal(self):
        menu = dict(rows=[[], [], []], values=[.1, .2, .3], visits=[3]*3)
        game = dict(seed=2, pair=[0, 1], probe=0, seat=2, error=None, winner=0,
                    choices=[{'retention': 1}, menu])
        self.assertEqual(extract(game, 2, [0, 1])['menus'], [menu])
        with self.assertRaises(ValueError):
            extract(game, 3, [0, 1])
        menu['visits'] = [4, 3, 2]
        with self.assertRaises(ValueError):
            extract(game, 2, [0, 1])
