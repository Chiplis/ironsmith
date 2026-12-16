import json
from pathlib import Path
import tempfile
import unittest
from study_checkpoint import FIELDS, reconstruct, verify


class StudyIdentityTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.write("duel-v18", dict(test=True))
        self.write("duel-v24-planner", dict(simulations=0))
        for v, keys in FIELDS.items():
            patch = dict.fromkeys(keys, "stub")
            patch["outcome_version"] = v
            self.write(f"duel-v{v}-" + ("pilot" if v == 27 else "study"), patch)
        self.deck = self.write("pool", dict(decks=[dict(id="a", main={"Island": 60})]))
        self.excluded = self.write(
            "excluded", dict(decks=[dict(id="b", main={"Plains": 60})])
        )

    def write(self, name, data):
        p = self.root / (name + ".json")
        p.write_text(json.dumps(data))
        return p

    def test_checkpoints_are_independent(self):
        for v in (84, 74, 73, 74, 84):
            data = reconstruct(self.root, v)
            self.assertEqual(data["outcome_version"], v)
            self.assertEqual("human_opening" in data, v == 74)
            self.assertEqual("redraw_value" in data, v == 84)
            saved = self.write("model", data)
            self.assertEqual(
                verify(self.root, saved, self.deck, self.excluded)["level"], f"study{v}"
            )
            with self.assertRaises(ValueError):
                verify(self.root, saved, self.deck, self.deck)
            self.write("model", dict(data, unrelated=True))
            with self.assertRaises(ValueError):
                verify(self.root, saved, self.deck, self.excluded)

    def test_search_only_replaces_board_evaluator_and_simulation_budget(self):
        patch = dict(schema="ironsmith-planner-v2", simulations=4, value=[], checks=[])
        self.write("duel-v95-search", patch)
        search = reconstruct(self.root, 95)
        baseline = reconstruct(self.root, 84)
        self.assertEqual(baseline["planner"]["simulations"], 0)
        self.assertEqual(search, dict(baseline, planner=patch))
        saved = self.write("model", search)
        self.assertEqual(
            verify(self.root, saved, self.deck, self.excluded)["level"], "search95"
        )
        self.write("duel-v95-search", dict(patch, simulations=0))
        with self.assertRaises(ValueError):
            reconstruct(self.root, 95)

    def test_lobby_direct_model_matches_frozen_v115(self):
        import hashlib

        assets = Path(__file__).resolve().parents[3] / "ironsmith-duel-ai"
        model = reconstruct(assets, 115)
        encoded = json.dumps(model, sort_keys=True, separators=(",", ":")).encode()
        self.assertEqual(
            hashlib.sha256(encoded).hexdigest(),
            "97b6158c57e13722a47e3df7d8afd3d610f8d5642b1280365a44546e0262d4d8",
        )
        saved = self.write("direct", model)
        self.assertEqual(verify(assets, saved, self.deck, self.excluded)["level"], "v115")

    def test_missing_or_unexpected_patch_fails(self):
        self.write("duel-v73-study", dict(outcome_version=73, wrong="field"))
        with self.assertRaises(ValueError):
            reconstruct(self.root, 74)
