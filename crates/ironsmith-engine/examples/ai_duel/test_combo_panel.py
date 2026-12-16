import json
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from combo_panel import check_policy, jobs, load_games, score, interval


def game(s, seat, win):
    return dict(
        pair=[1, 24],
        seat=seat,
        seed=s,
        probe=0,
        winner=win,
        error=None,
        events=[{"mulligans": 0}, {"mulligans": 0}],
        cycle_breaks=0,
        discarded_plans=0,
        payments=[0] * 4,
    )


class ComboPanelTest(unittest.TestCase):
    def test_no_pilot_opponent_or_seed_reuse_and_seat_balance(self):
        used = set()
        decks = set()
        for panel, size in [(False, 72), (True, 288)]:
            current = set()
            count = 0
            for i, j, ss in jobs(panel):
                current.update((i, j))
                self.assertEqual(sum(s % 2 for s in ss) * 2, len(ss))
                for s in ss:
                    self.assertNotIn(s, used)
                    used.add(s)
                    count += 1
            self.assertFalse(decks & current)
            decks.update(current)
            self.assertEqual(count, size)
        self.assertEqual(interval([0, 0, 0]), [0, 0])

    def test_wrong_seats_missing_rows_and_leakage_fail(self):
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "pair.jsonl"
            a, b = game(45, 2, 0), game(45, 1, 1)

            def load(*rows):
                path.write_text("".join(json.dumps(g) + "\n" for g in rows))
                return load_games(path, [1, 24], [45], [76, 81])

            self.assertEqual(load(a, b)[81], [b])
            for field in (
                dict(seat=0),
                dict(winner=None),
                dict(winner=False),
                dict(pair=[1, 23]),
                dict(probe=1),
                dict(error="cancelled"),
                dict(events=[{"combo_land": 1}, {}]),
            ):
                with self.subTest(field=field), self.assertRaises(ValueError):
                    load(a, dict(b, **field))
            with self.assertRaises(ValueError):
                load(a)
            with self.assertRaises(ValueError):
                load(a, b, b)
            with self.assertRaises(ValueError):
                load(dict(a, events=[{}, {"combo_return": 1}]), b)

    def test_mulligan_intervention_is_local_to_the_pilot(self):
        a, b = game(45, 2, 0), game(45, 1, 1)
        b["events"][1]["mulligans"] = 1
        result = score(a, b, 79)
        self.assertEqual(
            (result["new"], result["gain"], result["mulligan_changed"]), (1, 1, 1)
        )
        with self.assertRaises(ValueError):
            score(a, b, 81)
        b["events"][0]["mulligans"] = 1
        with self.assertRaises(ValueError):
            score(a, b, 79)

    def test_unrelated_checkpoint_changes_fail(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            obj = dict(outcome_version=76, opening="london-v1")
            (root / "v76.json").write_text(json.dumps(obj))
            candidate = dict(obj, outcome_version=81, combo="line-v1")
            path = root / "v81.json"
            path.write_text(json.dumps(candidate))
            check_policy(root, 81)
            for key in ("opening", "combo", "outcome_version"):
                path.write_text(json.dumps(dict(candidate, **{key: None})))
                with self.assertRaises(ValueError):
                    check_policy(root, 81)
