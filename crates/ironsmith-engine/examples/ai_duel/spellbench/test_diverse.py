"""Check archived deck assignments and held-out pair schedules without game data."""
from collections import Counter
import csv
import json
from pathlib import Path
import unittest

from diverse import FORMATS, modal_lands, pool_payload
from duels import panel_schedule


ROOT = Path(__file__).resolve().parent


class BenchmarkTests(unittest.TestCase):
    def setUp(self):
        manifest = ROOT / 'diverse-lists.jsonl'
        self.pools = {row['split']: row['ids'] for row in
                      map(json.loads, manifest.read_text().splitlines())}

    def test_disjoint_catalog_ids_and_equal_test_counts(self):
        ids = [key.split('/')[1] for keys in self.pools.values() for key in keys]
        self.assertEqual(len(ids), len(set(ids)))
        for split in ('test', 'confirm', 'third', 'fourth', 'fifth', 'sixth', 'seventh'):
            counts = Counter(key.split('/')[0] for key in self.pools[split])
            self.assertEqual(counts, dict.fromkeys(FORMATS, 8))

    def test_link_only_two_land_faces(self):
        faces = [dict(name=k, type_line='Land') for k in ('Front','Back')]
        self.assertEqual(modal_lands(dict(layout='modal_dfc', card_faces=faces)), faces)
        self.assertIsNone(modal_lands(dict(layout='transform', card_faces=faces)))
        faces[0]['type_line'] = 'Creature'
        self.assertIsNone(modal_lands(dict(layout='modal_dfc', card_faces=faces)))
        decks = [dict(main={'Front':4, 'Island':56})]
        payload = json.loads(pool_payload(decks, dict(Front='blue', Back='red', Island='basic'),
                                          {'Front':'Back'}))
        self.assertEqual(payload['decks'], decks)
        self.assertEqual(payload['links'], {'Front':{'back':'Back', 'transform':False}})
        self.assertEqual(payload['cards']['Back'], 'red')

    def test_reproduce_deals(self):
        for label, split, first in [('dev', 'dev', 270000000), ('early', 'dev', 270000000),
                                    ('mirror-dev', 'dev', 270000000), ('test', 'test', 280000000),
                                    ('retry', 'test', 280000000), ('original', 'test', 280000000),
                                    ('confirm', 'confirm', 340000000), ('deep', 'third', 360000000),
                                    ('pilot-dev', 'dev', 270000000), ('pilot', 'fourth', 420000000),
                                    ('world', 'fifth', 450000000), ('cards', 'sixth', 480000000),
                                    ('cards-dev', 'dev', 490000000), ('blend-dev', 'dev', 490000000),
                                    ('retention', 'seventh', 520000000)]:
            with self.subTest(label):
                decks = [dict(format=key.split('/')[0]) for key in self.pools[split]]
                expected = list(panel_schedule(decks, first, 1 if split == 'dev' else 2))
                with (ROOT / f'diverse-{label}.tsv').open() as src:
                    rows = list(csv.reader(src, delimiter='\t'))[1:]
                self.assertEqual([(int(s), [int(a), int(b)]) for s, a, b, _ in rows], expected)
                for *_, code in rows:
                    self.assertRegex(code, '^[01DET]{2}$')


if __name__ == '__main__':
    unittest.main()
