"""Dataset isolation, legal masks, and portable checkpoint tests."""
import json
import tempfile
import unittest
from pathlib import Path

import torch

import train
import train_value
import train_plans
import iterate


class DuelTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.games = self.root / "games.jsonl"
        self.choice = {"seat": 0, "kind": 1, "chosen": 1,
                       "rows": [[0.] * train.FEATURES, [1.] * train.FEATURES]}

    def write(self, seeds):
        with self.games.open("w") as out:
            for seed in seeds:
                print(json.dumps({"schema": train.SCHEMA, "seed": seed, "winner": 1,
                                  "samples": [self.choice, self.choice]}), file=out)

    def test_game_split_and_duplicate_protection(self):
        self.write([0, 1, 2])
        training, valid, _ = train.read_games(self.games)
        self.assertEqual((len(training), len(valid)), (4, 2))
        self.write([0, 1, 0])
        with self.assertRaisesRegex(ValueError, "repeated seed"):
            train.read_games(self.games)

    def test_out_of_range_choice_is_rejected(self):
        self.choice["chosen"] = 2
        self.write([0, 1])
        with self.assertRaisesRegex(ValueError, "invalid menu"):
            train.read_games(self.games)

    def test_spell_upgrade_preserves_old_logits_and_rejects_downgrade(self):
        batch = train.tensors([(self.choice["rows"], 1, 1)], "cpu")
        policy = self.root / "policy.json"
        old = train.make_model(None)
        train.export(old, batch, policy, {})
        bundle = self.root / "bundle.json"
        bundle.write_text(json.dumps({"schema": train_value.BUNDLE,
                                      "policy": json.loads(policy.read_text())}))
        n = train.INPUTS[train.SPELL_SCHEMA]
        new = train.make_model(bundle, n)
        expanded = torch.nn.functional.pad(batch[0], (0, n - train.FEATURES))
        torch.testing.assert_close(old(batch[0]), new(expanded))
        train.export(new, (expanded, *batch[1:]), policy, {})
        with self.assertRaisesRegex(ValueError, "incompatible"):
            train.make_model(policy)

    def test_target_rows_require_matching_schema(self):
        self.choice["kind"] = 3
        self.write([0, 1])
        with self.assertRaisesRegex(ValueError, "invalid menu"):
            train.read_games(self.games)
        self.choice["rows"] = [[x] * train.INPUTS[train.SPELL_SCHEMA] for x in (0., 1.)]
        self.write([0, 1])
        text = self.games.read_text().replace(train.SCHEMA, train.SPELL_SCHEMA)
        self.games.write_text(text)
        _, valid, _ = train.read_games(self.games)
        self.assertEqual(valid[0][2], 3)
        self.games.write_text(text.replace(train.SPELL_SCHEMA, train.SCHEMA, 1))
        with self.assertRaises(ValueError):
            train.read_games(self.games)

    def test_iteration_rejects_partial_or_unsearched_games(self):
        game = {"seed": 5, "searched": [0, 0], "changed": [0, 0]}
        self.games.write_text(json.dumps(game))
        with self.assertRaises(ValueError):
            iterate.summarize(self.games, 5, 1)
        game.update(searched=[2, 1], changed=[1, 0])
        self.games.write_text(json.dumps(game))
        with self.assertRaises(ValueError):
            iterate.summarize(self.games, 5, 2)
        self.assertEqual(iterate.summarize(self.games, 5, 1)["changed"], 1)

    def test_joint_plan_labels_are_legal_and_from_search(self):
        row = [0.] * train_plans.FEATURES
        menu = {"kind": 2, "prior": 0, "chosen": 1, "rows": [row, row], "scores": [0.1, 0.5]}
        def write(seeds):
            with self.games.open("w") as out:
                for seed in seeds:
                    print(json.dumps({"seed": seed, "winner": 0, "searched": [0, 1],
                                      "samples": [menu], "schema": train_plans.SCHEMA}), file=out)
        write([0, 1, 2])
        training, held, _ = train_plans.read_games(self.games)
        self.assertEqual((len(training), len(held)), (2, 1))
        write([0, 1, 1])
        with self.assertRaisesRegex(ValueError, "repeated"):
            train_plans.read_games(self.games)
        for field, bad in (("chosen", 0), ("prior", 2), ("kind", 3),
                           ("scores", [float("nan"), 0.]), ("rows", [row, row[1:]])):
            original = menu[field]
            menu[field] = bad
            write([0, 1])
            with self.assertRaisesRegex(ValueError, "invalid plan"):
                train_plans.read_games(self.games)
            menu[field] = original

    def test_joint_soft_labels_ignore_padding_and_prefer_winning_plans(self):
        scores = torch.tensor([[0.01, 0.02, 2.0], [0.2, 1.0, 2.0]])
        mask = torch.tensor([[True, True, False], [True, True, True]])
        labels = torch.tensor([1, 2])
        targets = train_plans.targets(scores, mask, labels)
        self.assertEqual(targets[0, 2], 0.)
        self.assertGreater(targets[0, 0], 0.)
        torch.testing.assert_close(targets.sum(1), torch.ones(2))
        torch.testing.assert_close(targets.argmax(1), labels)

    def test_plan_warm_start_updates_only_ranker(self):
        row = [0.] * train_plans.FEATURES
        rows = [row, [1.] * len(row)]
        menu = {"kind": 1, "prior": 0, "chosen": 0, "rows": rows, "scores": [2., 0.]}
        with self.games.open("w") as out:
            for seed in (0, 1, 2):
                print(json.dumps({"seed": seed, "winner": 0, "searched": [1, 0],
                                  "samples": [menu], "schema": train_plans.SCHEMA}), file=out)
        policy = {"input": [0.]}
        head = train_plans.fit(self.games, policy, 1, "cpu")
        self.assertEqual(policy, {"input": [0.]})
        policy["plans"] = head
        updated = train_plans.fit(self.games, policy, 1, "cpu")
        self.assertNotEqual(head["input"], updated["input"])
        self.assertEqual(updated["training"]["validation_menus"], 1)

    def test_opponent_features_use_the_prior_and_ignore_search_labels(self):
        rows = [[0.] * train_plans.FEATURES for _ in range(2)]
        rows[0][21] = 1.
        menu = (rows, 0, 2, [0.9, 0.2], 1)
        changed = (rows, 1, 2, [0.2, 0.9], 1)
        attack = (rows, 1, 1, [0.2, 0.9], 0)
        observations = train_plans.block_examples([menu, changed, attack])
        self.assertEqual(len(observations), 2)
        self.assertEqual(observations[0][0], observations[1][0])
        self.assertEqual([r[21] for r in observations[0][0]], [0., 1.])
        self.assertEqual(rows[0][21], 1.)
        with self.assertRaises(ValueError):
            train_plans.block_examples([attack])

    def test_opponent_fit_is_separate_from_our_policy(self):
        rows = [[0.] * train_plans.FEATURES, [1.] * train_plans.FEATURES]
        block = {"kind": 2, "prior": 0, "chosen": 1, "rows": rows, "scores": [0., 0.5]}
        with self.games.open("w") as output:
            for seed in (0, 1, 2):
                print(json.dumps({"seed": seed, "winner": 0, "searched": [1, 1],
                                  "samples": [block, dict(block, kind=1)],
                                  "schema": train_plans.SCHEMA}), file=output)
        policy = {"plans": train_plans.fit(self.games, {}, 1, "cpu")}
        original = json.dumps(policy)
        response = train_plans.fit(self.games, policy, 1, "cpu", opponent=True)
        self.assertEqual(json.dumps(policy), original)
        self.assertEqual(response["schema"], train_plans.OPPONENT)
        self.assertEqual(response["training"]["validation_menus"], 1)
        self.assertEqual(response["training"]["training_menus"], 2)

    def test_padding_is_never_a_move(self):
        rows = self.choice["rows"]
        batch = train.tensors([(rows, 1, 1), (rows + [rows[1]], 0, 2)], "cpu")
        policy = train.make_model(None)
        scores = train.logits(policy, *batch[:2])
        self.assertEqual(scores.softmax(dim=1)[0, 2].item(), 0.)
        self.assertTrue(torch.isfinite(scores[1, 2]))

    def test_outcome_uses_active_player_and_holds_out_whole_games(self):
        row = [0.] * train.FEATURES
        with self.games.open("w") as out:
            for seed, winner in [(1, 1), (2, None), (5, 0)]:
                print(json.dumps({"seed": seed, "winner": winner,
                                  "schema": train_value.VALUE_SCHEMA,
                                  "boards": [[0, row], [1, row]]}), file=out)
        training, valid, seeds = train_value.load_boards(self.games)
        self.assertEqual(seeds, {1, 2, 5})
        self.assertEqual([y for _, y in training], [0., 1., .5, .5])
        self.assertEqual([y for _, y in valid], [1., 0.])
        with self.games.open("a") as out:
            print(self.games.read_text().splitlines()[0], file=out)
        with self.assertRaisesRegex(ValueError, "duplicate"):
            train_value.load_boards(self.games)

    def test_value_data_rejects_missing_results_and_nonfinite_inputs(self):
        for winner, number in [(2, 0.), (0, float("nan"))]:
            game = {"seed": 1, "winner": winner, "schema": train_value.VALUE_SCHEMA,
                    "boards": [[0, [number] * train.FEATURES]]}
            self.games.write_text(json.dumps(game))
            with self.assertRaisesRegex(ValueError, "invalid"):
                train_value.load_boards(self.games)

    def test_export_can_resume_scoring(self):
        batch = train.tensors([(self.choice["rows"], 1, 1)], "cpu")
        path = self.root / "policy.json"
        before = train.make_model(None)
        train.export(before, batch, path, {})
        after = train.make_model(path)
        torch.testing.assert_close(before(batch[0]), after(batch[0]), atol=0, rtol=0)


if __name__ == "__main__":
    unittest.main()
