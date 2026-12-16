import unittest
import torch

from outcome_games import fork_indices, verify
from report_outcome import audit, heldout, sign_test
from train_outcome import choose_threshold, examples, split


def menu(player, kind="spell"):
    return dict(p=player, alt=False, kind=kind, row=[0.0] * 116)


class OutcomeTests(unittest.TestCase):
    def setUp(self):
        self.base = dict(
            mode="impact",
            seat=2,
            probe=0,
            error=None,
            winner=0,
            discarded_plans=0,
            menus=[menu(0), menu(1, "attack"), menu(0, "block"), menu(1, "target")],
            branches=[
                dict(probe=i, error=None, winner=w)
                for i, w in enumerate([1, 1, 0, None], 1)
            ],
        )

    def test_actor_relative_labels(self):
        self.assertEqual([y for _, _, y in examples(self.base)], [-1, 1, 0, 0.5])
        self.base["branches"][0]["error"] = "missing"
        self.assertEqual(len(list(examples(self.base))), 3)
        self.base["discarded_plans"] = 1
        self.assertFalse(list(examples(self.base)))

    def test_duplicate_and_non_training_rows(self):
        self.base["branches"].append(self.base["branches"][0])
        with self.assertRaises(ValueError):
            list(examples(self.base))
        self.base["seat"] = 0
        self.base["branches"] = []
        with self.assertRaises(ValueError):
            list(examples(self.base))

    def test_probe_balanced_and_reproducible(self):
        menus = self.base["menus"] + [menu(0)] * 100
        ix = fork_indices(menus, 4, 7)
        self.assertEqual(ix, fork_indices(menus, 4, 7))
        self.assertEqual(len({menus[i - 1]["kind"] for i in ix}), 4)
        self.assertEqual(fork_indices([], 1, 4), [])

    def test_replay_prefix_and_unique_intervention(self):
        alt = dict(
            self.base,
            menus=[dict(m, alt=i == 1) for i, m in enumerate(self.base["menus"])],
        )
        self.assertIsNone(verify(self.base, alt, 2))
        self.assertTrue(verify(self.base, dict(alt, discarded_plans=1), 2))
        self.assertTrue(verify(self.base, dict(alt, menus=[]), 2))
        for i in range(4):
            alt["menus"][i]["alt"] ^= True
            self.assertTrue(verify(self.base, alt, 2))
            alt["menus"][i]["alt"] ^= True

    def test_matchup_grouping(self):
        groups = [(0, i) for i in range(10)]
        folds = split(groups * 2)
        self.assertEqual(folds[:10].tolist(), folds[10:].tolist())
        self.assertEqual(len(set(folds.tolist())), 5)

    def test_disable_if_too_few_rescues_or_net_negative(self):
        pred = torch.ones(4)
        for y in ([1.0, 1.0, 0.0, 0.0], [1.0, 1.0, -1.0, -1.0]):
            self.assertEqual(choose_threshold(pred, torch.tensor(y)), 100.0)
        self.assertLess(
            choose_threshold(pred, torch.tensor([1.0, 1.0, 1.0, -1.0])), 1.0
        )

    def test_heldout_excludes_reordered_training_list(self):
        original = dict(cards={}, decks=[dict(main={"A": 1, "B": 1}, split="train")])
        extra = dict(cards={}, decks=[dict(main={"B": 1, "A": 1}, split="test")])
        with self.assertRaises(ValueError):
            heldout(original, extra)
        extra["decks"][0]["main"] = {"C": 2}
        self.assertEqual(heldout(original, extra)["decks"], extra["decks"])

    def test_audit_requires_both_seats_and_hashes(self):
        expected = [("modern", (0, 1), i, s) for i in range(2) for s in (0, 1)]
        games = [
            dict(
                format=f,
                pair=p,
                seed=i,
                seat=s,
                probe=0,
                mode="tournament",
                hashes={},
                error=None,
                winner=s if i == 0 else 1 - s,
                events=[{}, {}],
            )
            for f, p, i, s in expected
        ]
        result = audit(games, expected, {})
        self.assertTrue(result["complete"])
        self.assertEqual(result["points_rate"], 0.5)
        self.assertEqual(result["matchups"]["even"], 1)
        self.assertEqual(len(result["decisive_deals"]), 2)
        for invalid, hashes in ((games * 2, {}), (games, {"model": "wrong"})):
            with self.assertRaises(ValueError):
                audit(invalid, expected, hashes)
        games[-1]["error"] = "timeout"
        result = audit(games, expected, {})
        self.assertFalse(result["complete"])
        self.assertEqual(result["paired_games"], 2)
        self.assertEqual(audit(games[:-1], expected, {})["missing"], 1)

    def test_two_sided_sign(self):
        self.assertEqual(sign_test(6, 0), 0.03125)
        self.assertEqual(sign_test(0, 0), 1.0)
        self.assertEqual(sign_test(4, 2), sign_test(2, 4))
