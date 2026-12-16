import unittest
from copy import deepcopy
from report_local import interval, sign, summarize, validate, verify_retries


def example():
    data = dict(
        decks=[dict(name=str(i), format="legacy", split="test") for i in range(4)]
    )
    rows = [
        dict(
            seed=14100000 + n * 100,
            seat=s,
            probe=0,
            pair=[2 * n, 2 * n + 1],
            winner=s if n else 0,
            error=None,
        )
        for n in (0, 1)
        for s in (0, 1)
    ]
    return data, rows


class LocalPolicyTest(unittest.TestCase):
    def test_deal_must_have_both_seats_and_intended_pair(self):
        data, rows = example()
        validate(data, rows, 1, 0)
        for key, value in (("seat", 1), ("seed", 0), ("pair", [1, 0]), ("probe", 1)):
            other = deepcopy(rows)
            other[0][key] = value
            with self.assertRaises(ValueError):
                validate(data, other, 1, 0)
        with self.assertRaises(ValueError):
            validate(data, rows[:-1], 1, 0)

    def test_decks_repeated_over_shuffles_are_one_matchup(self):
        data, rows = example()
        extra = [dict(x, seed=x["seed"] + 1) for x in rows]
        stats = summarize(data, rows + extra)
        self.assertEqual(stats["record"], dict(wins=6, losses=2, draws=0))
        self.assertEqual(stats["matchups"]["ahead"], 1)
        self.assertEqual(stats["deals"]["ahead"], 2)
        self.assertEqual(interval(stats["details"]), [0.5, 1.0])
        self.assertEqual(sign(4, 0), 0.125)

    def test_discard_incomplete_deals(self):
        data, rows = example()
        rows[2]["error"] = "stalled"
        result = summarize(data, rows)
        self.assertEqual(result["paired_games"], 2)
        self.assertEqual(result["record"]["wins"], 1)
        self.assertEqual(result["completion"]["completed"], 3)

    def test_retry_checks_whole_pairs(self):
        _, raw = example()
        final = deepcopy(raw)
        raw[1]["error"] = "failed"
        final[0]["winner"] = 1
        self.assertEqual(verify_retries(raw, final), [14100000])
        final[3]["winner"] = 0
        with self.assertRaises(ValueError):
            verify_retries(raw, final)


class LocalManifestTest(unittest.TestCase):
    def test_blind_confirmation_rejects_a_renamed_training_deck(self):
        from local_policy import verify_split, FORMATS, COMMAND

        new = dict(
            decks=[
                dict(format=f, split="test", main={f + str(i): 60})
                for f in FORMATS + COMMAND
                for i in range(8)
            ]
        )
        verify_split({"decks": []}, new)
        old = dict(decks=[dict(new["decks"][0], name="Different title", split="train")])
        with self.assertRaises(ValueError):
            verify_split(old, new)

    def test_development_uses_only_prior_training_groups(self):
        from local_policy import development

        data = {"decks": [{"split": "train"}, {"split": "test"}]}
        result = development(data)
        self.assertEqual(result["role"], "development")
        self.assertEqual([x["split"] for x in result["decks"]], ["test", "unused"])
        self.assertEqual(data["decks"][0]["split"], "train")

    def test_runtime_policy_does_not_rewrite_networks(self):
        from local_policy import build

        initial = {"combat": {"planner": {"input": [1]}}}
        policy = build(initial, "v16")
        self.assertFalse(policy["engines"])
        self.assertTrue(policy["tactics"])
        self.assertTrue(policy["resources"])
        self.assertEqual(policy["battle"], 0)
        self.assertEqual(policy["combat"], initial["combat"])
        self.assertNotIn("tactics", initial)
