import json
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from human_panel import assignments, audit as human
from strategy_pool import RULES, classify
from strategy_bench import audit, deck_at, schedule
from train_outcome import points
from world_labels import load, adjusted


def pool():
    return dict(
        decks=[
            dict(
                style=style,
                split="test",
                id=str(i),
                name=style,
                format="modern",
                main={str(i): 60},
            )
            for i, style in enumerate(RULES)
        ]
    )


class Futures(unittest.TestCase):
    def test_mean_delta_and_invalid_world(self):
        game = dict(seed=97, pair=[0, 2], winner=0)
        menu = {"p": 1}
        branch = dict(probe=8, winner=1)
        record = dict(
            hashes=dict(manifest="m", base="v", binary="b"),
            seed=97,
            pair=[0, 2],
            probe=8,
            error=None,
            original=[0, 1],
            menu=menu,
            worlds=[
                dict(salt=1, error=None, base={"winner": 1}, alt={"winner": 0}),
                dict(salt=2, error=None, base={"winner": 1}, alt={"winner": 1}),
                dict(salt=3, error="different prefix"),
            ],
        )
        with TemporaryDirectory() as folder:
            p = Path(folder) / "worlds"
            p.write_text(json.dumps(record) + "\n")
            extra, report = load(p, "m", "v")
            self.assertEqual(report["groups"]["changed"]["opposite_direction"], 1)
            self.assertEqual(adjusted(extra, game, branch, menu, points), 0.0)
            self.assertEqual(extra, {})
            with self.assertRaises(ValueError):
                adjusted(load(p, "m", "v")[0], game, branch, {"p": 0}, points)
            record["worlds"][1]["salt"] = 1
            p.write_text(json.dumps(record))
            with self.assertRaises(ValueError):
                load(p, "m", "v")

    def test_observer_and_hidden_controls(self):
        self.assertEqual(deck_at([17, 18], 25800101, 1), 17)
        self.assertEqual(deck_at([17, 18], 25800100, 1), 18)
        self.assertEqual(deck_at([37, 38], 25801701, 0), 38)

    def test_strategy_labels(self):
        for label, style in [
            ("Red Deck Wins", "aggro"),
            ("Jeskai Control", "control"),
            ("Lotus Field", "combo"),
            ("The Rock", "midrange"),
            ("Dimir Tempo", "tempo"),
            ("Scepter Chant", "prison"),
            ("Urzatron", "ramp"),
            ("Affinity", "synergy"),
            ("Custom", None),
        ]:
            self.assertEqual(classify(label), style)

    def test_coverage_and_attribution(self):
        data = pool()
        jobs = schedule(data, 1)
        for seat in (0, 1):
            self.assertEqual(
                sorted(deck_at(pair, s, seat) for _, pair, s in jobs),
                list(range(len(RULES))),
            )
        rows = [
            dict(
                seed=s,
                pair=pair,
                format=fmt,
                hashes={},
                error=None,
                games=[
                    dict(seat=p, winner=0, events=[{}, {}], error=None)
                    for p in (2, 0, 1)
                ],
            )
            for fmt, pair, s in jobs
        ]
        rows[0]["games"][2]["winner"] = 1
        r = audit(data, rows, {}, 1)
        self.assertEqual(len(r["flips"]), 1)
        self.assertEqual(r["flips"][0]["deck"], rows[0]["pair"][1])
        self.assertEqual(r["counts"]["overall"]["gain"], 1)
        self.assertEqual(r["counts"]["overall"]["points"], len(jobs) + 1)
        with self.assertRaises(ValueError):
            audit(data, rows[:-1], {}, 1)
        with self.assertRaises(ValueError):
            audit(data, rows + rows, {}, 1)
        with self.assertRaises(ValueError):
            audit(data, rows, {"changed": True}, 1)

    def test_failing_control_excludes_both_seats(self):
        jobs = schedule(pool(), 1)
        rows = [
            dict(seed=s, pair=pair, format=fmt, hashes={}, error="failed", games=[])
            for fmt, pair, s in jobs
        ]
        r = audit(pool(), rows, {}, 1)
        self.assertFalse(r["counts"])
        self.assertEqual(len(r["errors"]), len(jobs))

    def test_human_sheet_rejects_unverified_or_duplicate_records(self):
        plan = assignments(pool(), "candidate", "pool", 4, 4)
        self.assertEqual(len(set((p["participant"], p["strategy"]) for p in plan)), 32)
        rows = [dict(p, result="", verified_player="", evidence="") for p in plan]
        with TemporaryDirectory() as folder:
            root = Path(folder)
            self.assertFalse(human(rows, plan, root)["complete"])
            rows[0].update(result="ai", evidence="a")
            with self.assertRaises(ValueError):
                human(rows, plan, root)
            (root / "evidence").mkdir()
            (root / "evidence/a").write_text("example")
            rows[0]["verified_player"] = "yes"
            self.assertFalse(human(rows, plan, root)["all_lower_bounds_at_least_half"])
            rows[1].update(result="ai", verified_player="yes", evidence="a")
            with self.assertRaises(ValueError):
                human(rows, plan, root)

    def test_balanced_human_games_reverse_lists_and_starting_seat(self):
        data = pool()
        with self.assertRaises(ValueError):
            assignments(data, "candidate", "pool", 4, 4, paired=True)
        data["decks"] += [
            dict(d, id="b" + d["id"], main={"b" + d["id"]: 60}) for d in data["decks"]
        ]
        rows = assignments(data, "candidate", "pool", 24, 4, paired=True)
        self.assertEqual(len(rows), 24 * len(RULES))
        for style in RULES:
            games = [r for r in rows if r["strategy"] == style]
            self.assertEqual(len(set(r["participant"] for r in games)), 24)
            for left, right in zip(games[::2], games[1::2]):
                self.assertEqual(left["ai_deck"], right["human_deck"])
                self.assertEqual(right["ai_deck"], left["human_deck"])
                self.assertNotEqual(left["first"], right["first"])
                self.assertNotEqual(left["ai_deck"], left["human_deck"])

        jobs = schedule(data, 9, "paired")
        self.assertEqual(len({s for _, _, s in jobs}), 12 * len(RULES))
        self.assertTrue(
            all(
                i != j and data["decks"][i]["style"] == data["decks"][j]["style"]
                for _, (i, j), _ in jobs
            )
        )

    def test_reference_matches_format_and_exact_deck_label(self):
        from opening_reference import reference

        row = dict(id="x", format="pauper", name="Tron", kept=4, samples=5)
        other = dict(row, id="y", format="modern")
        r = reference([row, other, dict(row, id="z", name="Monster Tron")])
        self.assertEqual(len(r), 1)
        self.assertEqual(r[0]["lists"], ["x"])
        self.assertEqual(r[0]["rate"], 0.8)
        with self.assertRaises(ValueError):
            reference([row, row])
