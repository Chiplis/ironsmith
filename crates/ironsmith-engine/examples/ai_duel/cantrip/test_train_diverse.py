"""Checks for format weighting, state perspective and leakage in retraining."""
import hashlib
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import torch

from train_diverse import samples, td_targets


class PositionTests(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.folder = self.root / 'train-888'
        self.folder.mkdir()
        pool = self.root / 'train.json'
        pool.write_text(json.dumps({'decks': [{'format': i//2} for i in range(12)]}))
        pairs = [[i, i+1] for i in range(0, 12, 2)]
        (self.folder/'manifest.json').write_text(json.dumps({
            'hashes': {pool.name: hashlib.sha256(pool.read_bytes()).hexdigest()},
            'tasks': pairs
        }))
        for i, pair in enumerate(pairs):
            rows = []
            for j in range(2 if i == 0 else 1):
                rows.append(json.dumps(dict(
                    seed=888 + i*2+j, pair=pair, winner=1, error=None,
                    samples=[dict(x=[0.0]*224, seat=s, y=s, turn=k//2+1) for k, s in enumerate([0, 1]*(j+1))]
                )))
            (self.folder / f'games-{i:04}.jsonl').write_text('\n'.join(rows))

    def test_bootstrap_follows_own_seat_to_terminal(self):
        rows = [dict(seat=s, y=s) for s in [0, 1, 0, 1, 0]]
        predictions = [.1, .9, .25, .75, .5]
        self.assertEqual(td_targets(rows, predictions, .5), [.25, .875, .25, 1, 0])
        self.assertEqual(td_targets(rows, predictions, 1.), [0, 1, 0, 1, 0])

    def test_equal_format_and_game_contributions(self):
        (_, _, w), info = samples(self.root, 'train', [888])
        self.assertEqual(info['games'], 7)
        self.assertAlmostEqual(float(w.mean()), 1., places=6)
        self.assertTrue(torch.isclose(w[:2].sum(), w[2:6].sum()))
        self.assertTrue(torch.isclose(w[:6].sum(), w[6:8].sum()))

    def test_matched_labels_respect_turn_seat_and_starter(self):
        path = self.folder / 'games-0000.jsonl'
        game = json.loads(path.read_text().splitlines()[0])
        game.update(seed=900, winner=0)
        for sample in game['samples']:
            sample['y'] = 1 - sample['seat']
        game['samples'].append(dict(game['samples'][0], turn=2))
        with path.open('a') as out:
            out.write('\n' + json.dumps(game))
        (_, _, _, pairs), info = samples(self.root, 'train', [888], matched=True)
        self.assertEqual(info['comparisons'], 2)
        self.assertEqual(pairs.tolist(), [[6, 0], [1, 7]])

    def test_wrong_winner_perspective_fails(self):
        path = self.folder / 'games-0001.jsonl'
        g = json.loads(path.read_text())
        g['samples'][0]['y'] = 1
        path.write_text(json.dumps(g))
        with self.assertRaisesRegex(ValueError, 'perspective'):
            samples(self.root, 'train', [888])

    def test_training_pool_must_match_manifest(self):
        (self.root / 'train.json').write_text('{"decks":[]}')
        with self.assertRaisesRegex(ValueError, 'pool mismatch'):
            samples(self.root, 'train', [888])


if __name__ == '__main__':
    unittest.main()
