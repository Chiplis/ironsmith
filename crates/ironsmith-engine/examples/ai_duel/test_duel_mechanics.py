"""Verify pairing, coverage evidence and assembly of the duel model."""
import json
import unittest

from duel_mechanics import audit, flight, open_lists, pack, summarize
from train_curriculum import SCHEMA


def batch(seed, scores):
    wins = sum(scores) // 2
    return {
        "first_seed": seed, "pairs": len(scores), "opponent": "baseline",
        "wins": wins, "losses": len(scores) * 2 - wins, "draws": 0,
        "mechanics": {"mixed_decks": True, "candidate": {"warp": 1},
                      "opponent": {}, "pair_half_points": scores,
                      "wins_by_seat": [min(wins, len(scores)), max(0, wins - len(scores))]},
    }


class MechanicsTests(unittest.TestCase):
    def test_open_lists_only_changes_interaction_flag(self):
        student = dict(schema="ironsmith-projected-value-v1")
        base = dict(schema="ironsmith-duel-spells-v3", combat=dict(student=student, lookahead=False))
        checkpoint = open_lists(base)
        self.assertNotIn("interaction", base["combat"])
        self.assertEqual(checkpoint["combat"]["interaction"], "open-lists-v1")
        self.assertEqual(checkpoint["combat"]["student"], student)
        for invalid in [checkpoint, {}, dict(base, combat=dict(student=student, lookahead=True))]:
            with self.assertRaises(ValueError):
                open_lists(invalid)

    def test_open_lists_cannot_mix_different_decks_or_modes(self):
        first = batch(0, [2])
        first["mechanics"]["interactive_decks"] = True
        with self.assertRaises(ValueError):
            summarize([first])
        first["starting_decks"] = [{"A": 40}, {"B": 40}]
        self.assertEqual(summarize([first])["starting_decks"], first["starting_decks"])
        for other in [batch(1, [2]), dict(first, first_seed=1, starting_decks=[{"A": 40}]*2)]:
            with self.assertRaises(ValueError):
                summarize([first, other])

    def test_counts_deals_once(self):
        report = summarize([batch(7, [4, 4, 2]), batch(2, [4, 0])])
        self.assertEqual(report["pairs_ahead_even_behind"], [3, 1, 1])
        self.assertEqual(report["win_rate"], 0.7)
        self.assertEqual(report["events"]["candidate"]["warp"], 2)
        self.assertEqual(report["paired_sign_p"], 0.625)
        self.assertEqual(summarize([batch(1, [2, 2])])["paired_sign_p"], 1)

    def test_reject_overlapping_or_mismatched_batches(self):
        first = batch(2, [2, 2])
        invalid = batch(4, [4])
        invalid["mechanics"]["mixed_decks"] = False
        advanced = batch(4, [2])
        advanced["mechanics"]["advanced_decks"] = True
        for other in [batch(3, [2]), invalid, advanced, dict(batch(4, [4]), draws=1)]:
            with self.assertRaises(ValueError):
                summarize([first, other])

    def test_compare_same_menu_and_reject_repeat_games(self):
        m = dict(options=3, fast=0, student=1, search=1, control=1, fast_ns=800,
                 student_ns=2000, search_ns=4000)
        game = dict(schema="ironsmith-attack-audit-v1", seed=1, menus=[m])
        report = audit([game])
        self.assertEqual(report["matching_search"], dict(fast=0, control=1, student=1))
        self.assertEqual(report["median_us"]["student"], 2)
        with self.assertRaises(ValueError):
            audit([game, game])
        with self.assertRaises(ValueError):
            audit([dict(game, menus=[dict(m, control=3)])])

    def test_reject_mixed_extensions(self):
        first, second = batch(1, [2]), batch(2, [2])
        second["mechanics"]["extended_decks"] = True
        with self.assertRaises(ValueError):
            summarize([first, second])

    def test_airborne_challenge_removes_ground_training_duplicates(self):
        def sample(kind, life):
            rows = [[1, life] + [0] * 22, [1, life, 1] + [0] * 21]
            return json.dumps(dict(schema=SCHEMA, rows=rows, choices=["none", "reach"],
                                   pick=1, scores=[1, 3], lesson=kind))
        challenge = [sample("flying_reach", x) for x in [1, 2, 2]]
        result = flight([sample("multiple", 1)], challenge)["flying_reach"]
        self.assertEqual((result["right"], result["excluded"]), (1, 2))

    def test_pack_preserves_ordinary_policy_and_search(self):
        base = {"schema": "ironsmith-duel-spells-v3"}
        head = {"schema": SCHEMA}
        for original in [base, {"schema": "ironsmith-duel-v2", "policy": base, "value": {}}]:
            result = pack(original, head)
            self.assertEqual(result.pop("mechanics"), head)
            self.assertEqual(result, original)
            self.assertNotIn("mechanics", original)
        with self.assertRaises(ValueError):
            pack({"schema": "ironsmith-duel-v1"}, head)


if __name__ == "__main__":
    unittest.main()
