"""Checks that the paired game test changes only the transformer checkpoint."""

from copy import deepcopy
import json
import os
from pathlib import Path
import unittest


if Path("v125-64.pt").exists():
    from jepa_scale_duels import RUNS, paired, register


@unittest.skipUnless(Path("v125-64.pt").exists(), "requires prepared Cantrip archive")
class TestScaleDuels(unittest.TestCase):
    def setUp(self):
        self.spec = dict(
            schedule="s", actor="a", position="p", texts="t", source={"file.py": "one"}
        )
        self.hashes = {"jepa": "1", "control": "2"}
        self.arms = {
            arm: dict(
                schedule="s",
                cfg=dict(
                    actor_sha256="a",
                    position_sha256="p",
                    texts_sha256="t",
                    code_sha256={"file.py": "one"},
                    transformer=name,
                    transformer_sha256=self.hashes[arm],
                    card_mode="paired",
                    budget=64,
                ),
            )
            for arm, name in RUNS.items()
        }

    def test_reject_one_sided_changes(self):
        paired(self.spec, self.hashes, self.arms)
        for key, val in [
            ("budget", 65),
            ("transformer", RUNS["control"]),
            ("transformer_sha256", "3"),
            ("card_mode", "leaf"),
            ("code_sha256", {"file.py": "two"}),
        ]:
            arms = deepcopy(self.arms)
            arms["jepa"]["cfg"][key] = val
            with self.subTest(key=key), self.assertRaises(ValueError):
                paired(self.spec, self.hashes, arms)

    def test_reject_both_players_changing_together(self):
        for k in ("actor", "position", "texts", "schedule"):
            with self.subTest(key=k), self.assertRaises(ValueError):
                paired(dict(self.spec, **{k: "new"}), self.hashes, self.arms)
        self.hashes["jepa"] = "2"
        self.arms["jepa"]["cfg"]["transformer_sha256"] = "2"
        with self.assertRaises(ValueError):
            paired(self.spec, self.hashes, self.arms)

    @unittest.skipUnless(os.getenv("JEPA_DUELS_RUN"), "requires frozen duel plan")
    def test_registered(self):
        root = Path(os.environ["JEPA_DUELS_RUN"])
        expected = json.loads((root / "scale-duels-38x25/settings.json").read_text())
        spec, _ = register(root)
        self.assertEqual(spec, expected)
        self.assertEqual(spec["games"], 96)
        self.assertEqual(spec["flags"][:2], ["--split", "development"])
        self.assertNotIn("--limit", spec["flags"])
