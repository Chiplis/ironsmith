import unittest
import io, tempfile, json
from copy import deepcopy
import catalog_decks
from report_catalog import compare
from run_catalog import interventions, matchups, retry_jobs
from train_catalog import build, examples, verified, score


def sample(seed=11, seat=2):
    menu = dict(turn=2, kind="boolean", p=0, alt=False, row=[1] + [0] * 63)
    return dict(
        seed=seed,
        pair=[0, 1],
        winner=0,
        seat=seat,
        probe=0,
        error=None,
        material=[[1, 0.0], [2, 0.0], [3, 1.0], [4, 2.0]],
        menus=[menu],
        categories=[{"boolean": [1, 1, 1, 0, 0]}, {"priority": [1, 0, 0, 0, 0]}],
    )


def branch(g):
    b = deepcopy(g)
    b.update(probe=1, winner=1)
    b["menus"][0]["alt"] = True
    return b


class CatalogTests(unittest.TestCase):
    def test_replay_entire_failed_pair(self):
        games = [sample(seed, seat) for seed in (1, 2) for seat in (0, 1)]
        games[-1]["error"] = "wall-clock limit"
        stream = io.StringIO()
        with tempfile.NamedTemporaryFile(mode="w") as f:
            for g in games:
                print(json.dumps(g), file=f)
            f.flush()
            todo = retry_jobs(
                f.name, [(0, [0, 1], range(1, 3))], lambda n, i: i, stream, "arena", 4
            )
        self.assertEqual(todo, [(0, [0, 1], [2])])
        self.assertEqual(
            [json.loads(line)["seed"] for line in stream.getvalue().splitlines()],
            [1, 1],
        )

    def test_schedule_holds_out_all_evaluation_lists(self):
        data = {
            "decks": [
                dict(format=fmt, split="test" if i % 4 == 1 else "train")
                for fmt in ("legacy", "commander", "paupercommander")
                for i in range(16)
            ]
        }
        pairs = lambda split, n: [pair for _, pair in matchups(data, split, n)]
        used = lambda split, n: sorted(i for pair in pairs(split, n) for i in pair)
        self.assertEqual(used("train", 0), used("train", 1))
        self.assertEqual(len(set(used("train", 0))), 36)
        self.assertFalse(set(used("train", 0)) & set(used("test", 0)))
        self.assertEqual(pairs("test", 0)[0], [1, 5])
        self.assertFalse(any(pair in pairs("train", 0) for pair in pairs("train", 1)))

    def test_reverses_labels_when_v14_already_chose_second_answer(self):
        g = sample()
        b = branch(g)
        g["menus"][0]["alt"] = True
        b["menus"][0]["alt"] = False
        rows, stats = examples([{"split": "train"}] * 2, [g, b])
        self.assertEqual(rows[0][3], 1)
        self.assertEqual(stats["base_second"], 1)
        self.assertFalse(verified(g, g))

    def test_metadata(self):
        card = dict(
            name="Dummy",
            type_line="Creature",
            mana_cost="{G}",
            power="1",
            toughness="2",
            oracle_text="Reach",
        )
        self.assertEqual(
            catalog_decks.source(card),
            "Mana cost: {G}\nType: Creature\nPower/Toughness: 1/2\nReach",
        )

    def test_interventions_disjoint(self):
        g = sample()
        g["menus"] *= 12
        indices = interventions(g, 4)
        self.assertEqual(len(set(indices)), 4)
        self.assertEqual(indices, interventions(g, 4))
        self.assertEqual(interventions(dict(g, error="aborted"), 4), [])

    def test_unchanged_prefix(self):
        g = sample()
        b = branch(g)
        self.assertTrue(verified(g, b))
        b["material"][1][1] = 2
        self.assertFalse(verified(g, b))
        b = branch(g)
        b["menus"][0]["row"][1] = 1
        self.assertFalse(verified(g, b))

    def test_reward_direction_and_precedence(self):
        g = sample()
        b = branch(g)
        m = g["menus"][0]
        b["material"][-1][1] += 10
        self.assertEqual(score(g, b, m), -1)
        b["winner"] = 0
        self.assertGreater(score(g, b, m), 0)
        self.assertLess(score(g, b, dict(m, p=1)), 0)
        self.assertEqual(score(g, g, m), 0)

    def test_rejects_evaluation_data(self):
        g = sample()
        for decks, games in [
            ([{"split": "test"}] * 2, [g]),
            ([{"split": "train"}] * 2, [g, g]),
            ([{"split": "train"}] * 2, [dict(g, seat=1)]),
        ]:
            with self.assertRaises(ValueError):
                examples(decks, games)

    def test_determinism_and_unchanged_base_weights(self):
        data = {"decks": [{"split": "train"}] * 2}
        games = [g for seed in range(6) for g in (sample(seed), branch(sample(seed)))]
        old = {"policy": "fixed"}
        one = build(data, games, old)
        self.assertEqual(one, build(data, list(reversed(games)), old))
        self.assertEqual(one["prompts"]["kinds"], ["boolean"])
        self.assertEqual(len(one["prompts"]["input"][0]), 64)
        self.assertEqual(one["policy"], old["policy"])
        self.assertNotIn("prompts", old)

    def test_format_pairing_and_deck_holdout(self):
        data = {
            "decks": [
                dict(format=f, split=s)
                for f in ["a", "b"]
                for s in ["train", "test"]
                for _ in range(4)
            ]
        }
        sets = [
            {d for _, pair in matchups(data, s, 0) for d in pair}
            for s in ["train", "test"]
        ]
        self.assertFalse(sets[0] & sets[1])
        self.assertEqual(len(sets[0] | sets[1]), 16)

    def test_only_complete_pairs_score(self):
        decks = {"decks": [dict(format="f", split="test")] * 2}
        a, b = sample(), sample(12)
        x = sample(seat=0)
        y = dict(sample(seat=1), winner=1)
        z = sample(12, seat=0)
        w = dict(sample(12, seat=1), error="timeout")
        x["categories"][0]["boolean"] = [1, 0, 1, 1, 1]
        report = compare(decks, [a, b], [x, y, z, w])
        self.assertEqual(report["overall"]["deals"], 1)
        self.assertEqual(report["overall"]["paired"]["wins"], 2)
        self.assertEqual(report["overall"]["raw"]["wins"], 3)
        self.assertEqual(report["candidate"]["overrides"], 1)
        self.assertEqual(report["candidate"]["total"], 2)
        self.assertEqual(report["matched_baseline"]["fallback"], 1)
        with self.assertRaises(ValueError):
            compare(decks, [a, b], [x, y, z])


class InferenceAuditTests(unittest.TestCase):
    def test_fixed_menus_and_native_answer_audit(self):
        from report_catalog import check_policy

        model = {
            "prompts": {
                "kinds": ["boolean"],
                "input": [[1.0] + [0.0] * 63],
                "output": [1.0],
                "bias": [0.0],
            }
        }
        baseline = sample()
        candidate = branch(baseline)
        candidate.update(seat=0, probe=0)
        report = check_policy(model, [baseline], [candidate])
        self.assertEqual(report["verified_arena_choices"], 1)
        self.assertEqual(report["fixed_menus"]["boolean"]["changed"], 1)
        candidate["menus"][0]["alt"] = False
        with self.assertRaises(ValueError):
            check_policy(model, [baseline], [candidate])
