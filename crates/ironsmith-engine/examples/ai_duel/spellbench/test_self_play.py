"""Check native collection against the original per-game path on real deals."""
from argparse import Namespace
import gzip
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import belief


ROOT = Path(__file__).resolve().parents[5]
BINARY = ROOT / "target/release/examples/ai_duel"


@unittest.skipUnless(BINARY.exists() and (ROOT / "cards.json").exists(),
                     "build the release ai_duel example and provide cards.json")
class SelfPlayParity(unittest.TestCase):
    def test_training_and_update(self):
        # Two pool pairs, an odd seed (seat exchange), then the first deal
        # again to expose leaked search or pilot state across games.
        games = [(713000030, [1, 2]), (713000113, [3, 0]), (713000030, [1, 2])]
        previous = Path.cwd()
        self.addCleanup(os.chdir, previous)
        os.chdir(ROOT)
        with TemporaryDirectory() as tmp, patch.object(belief, "schedule", return_value=games):
            paths = [Path(tmp) / name for name in ("legacy", "native")]
            for path in paths:
                belief.prepare(path)
                with gzip.open(belief.LAB / "belief-action.json.gz") as src:
                    (path / "initial.json").write_bytes(src.read())
            for mode in ("train", "update"):
                results = []
                for path in paths:
                    args = Namespace(root=path, pool="creatures", mode=mode, workers=2,
                                     rounds=1, binary=BINARY, timeout=60, retry=False,
                                     legacy=path.name == "legacy")
                    belief.play(args)
                    with (path / f"{mode}-creatures.jsonl").open() as stream:
                        results.append(list(map(json.loads, stream)))
                self.assertEqual(len(results[0]), len(games))
                for a, b in zip(*results, strict=True):
                    self.assertIsNone(a["error"])
                    self.assertTrue(a["chosen"])
                    for key in ("seed", "pair", "winner", "error", "coverage", "chosen"):
                        self.assertEqual(a[key], b[key], (mode, a["seed"], key))
