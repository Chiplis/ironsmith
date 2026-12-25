"""Check that pilot training uses single, same-prefix alternate continuations."""
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from test_strategy import trace
from train_diverse_pilot import digest, records, prompt_data


class PilotTests(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        pool, self.games = trace()
        path = self.root/'trials-train-1'
        path.mkdir()
        for name in ('frozen', 'ui115.json', 'train.json'):
            (self.root/name).write_text(json.dumps(pool))
        manifest = dict(schedule=[[16020000, [0, 1]]],
                        hashes={f.name: digest(f) for f in self.root.iterdir() if f.is_file()})
        (path/'manifest.json').write_text(json.dumps(manifest))
        self.file = path/'16020000.jsonl'

    def check(self):
        self.file.write_text(''.join(json.dumps(g)+'\n' for g in self.games))
        return records(self.root, 'train', 1)[1]

    def test_labels_from_actor_perspective(self):
        stats = self.check()
        self.assertEqual((stats['rescued'], stats['lost']), (1, 1))

    def test_prompt_alternative_was_already_chosen(self):
        source, branch, _ = self.games
        menu = dict(source['menus'][0], kind='boolean', row=[1.] + [0.]*63, alt=True)
        _, labels = prompt_data([(False, source, [(menu, branch)])])
        # Seat 1 wins only by returning to the first answer.
        self.assertEqual(labels.tolist(), [-1.])

    def test_different_prefix_rejected(self):
        self.games[2]['boards'][0][2][0] += .1
        with self.assertRaisesRegex(ValueError, 'board prefix'):
            self.check()

    def test_duplicate_branch_rejected(self):
        self.games.append(self.games[1])
        with self.assertRaisesRegex(ValueError, 'identity'):
            self.check()


if __name__ == '__main__':
    unittest.main()
