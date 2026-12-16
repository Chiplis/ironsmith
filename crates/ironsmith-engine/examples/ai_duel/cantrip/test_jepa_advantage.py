"""Run from a prepared v125 archive with PYTHONDONTWRITEBYTECODE=1."""

import copy
import gzip
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import threading
import unittest

READY = Path("v125-64.pt").is_file() and Path("teacher/0000.json.gz").is_file()
if READY:
    import numpy as np
    from jepa_intervene import select, trace, alternatives, later
    from jepa_advantage import (
        points,
        summary,
        pack,
        Forest,
        fit_forest,
        Challenger,
        ranking,
    )
    from jepa_league import verify
    from jepa_decisions import changes
    from jepa_responses import single_spell, STACK


@unittest.skipUnless(READY, "requires v125 archive")
class AdvantageTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        with gzip.open("teacher/0000.json.gz") as f:
            data = json.load(f)
        cls.rows = [
            {k: r[k] for k in ("x", "turn", "actor", "ask", "base")}
            for g in data
            for r in g["rows"]
        ]
        cls.row = next(r for r in cls.rows if r["turn"] >= 2 and alternatives(r))

    def test_alternatives_and_sampling(self):
        ref = self.rows[:180]
        a = select(ref, 50, 8)
        self.assertTrue(a)
        # Outcome and hidden truth cannot influence proposal selection.
        self.assertEqual(a, select([dict(r, winner=0) for r in ref], 50, 8))
        self.assertEqual(len({i for i, _ in a}), len(a))
        for i, move in a:
            self.assertNotEqual(move, ref[i]["base"])
            self.assertLess(move, bytes.fromhex(ref[i]["x"])[4])
        with self.assertRaises(ValueError):
            alternatives(dict(self.row, truth=[]))

    def test_one_move_and_prefix_verification(self):
        r = self.row
        base = r["base"]
        alt = alternatives(r)[0]

        class Host:
            def __init__(self):
                self.commands = []

            def ask(self, *args):
                self.commands.append(args)
                return r if len(self.commands) <= 3 else {"winner": 1}

        h = Host()
        rows, _ = trace(h, 11)
        self.assertEqual(
            h.commands,
            [("start", 11, 2), ("finish", base), ("play", base), ("play", base)],
        )
        h = Host()
        trace(h, 11, rows, 1, alt)
        self.assertEqual(
            h.commands,
            [("start", 11, 2), ("finish", base), ("play", alt), ("play", base)],
        )
        with self.assertRaises(ValueError):
            trace(Host(), 11, rows, 1, base)
        for k in ("base", "x", "turn", "actor", "ask"):
            bad = copy.deepcopy(rows)
            bad[0][k] = None
            with self.assertRaises(ValueError):
                trace(Host(), 11, bad, 1, alt)
        self.assertEqual(
            later(
                [
                    r,
                    dict(r, turn=r["turn"] + 1, actor=1 - r["actor"]),
                    dict(r, turn=r["turn"] + 2, x="mine"),
                ],
                0,
            ),
            "mine",
        )

    def test_terminal_scoring_and_capping(self):
        for seat in (0, 1):
            self.assertEqual(points(seat, seat) - points(1 - seat, seat), 1)
            self.assertEqual(points(None, seat) - points(seat, seat), -0.5)
        rows = [
            dict(seed=2, actor=s, ask="Priority", gain=y)
            for s, y in [(0, 1), (0, -1), (1, -1), (1, 0)]
        ]
        d = summary(rows, [(0.1, 0), (0.3, 0), (0, 0.2), (0.2, 0)], 0.05)["all"]
        self.assertEqual(d["selected_help"], 1)
        self.assertEqual(d["selected_harm"], 0)
        self.assertEqual(d["selected_same"], 1)
        self.assertEqual(d["net"], -1)

    def test_ranking_splits_ties_and_skips_missing_outcomes(self):
        scores = np.array([0.6, 0.2, 0.2, 0.1])
        result = ranking(scores, np.array([1, 0, -1, 1]))
        self.assertEqual(result["help_vs_harm"], 0.5)
        self.assertEqual(result["help_vs_same"], 0.5)
        self.assertEqual(result["same_vs_harm"], 0.5)
        result = ranking(scores, np.array([1, -1, -1, -1]))
        self.assertEqual(result["help_vs_harm"], 1)
        self.assertIsNone(result["same_vs_harm"])

    def test_spell_probe_excludes_history_and_abilities(self):
        d = dict(
            kind=np.array([[6, 3]]),
            cats=np.full((1, 2, 1), STACK),
            nums=np.zeros((1, 2, 86)),
        )
        self.assertEqual(single_spell(d), 1)
        d["nums"][0, 1, 85] = 1
        self.assertIsNone(single_spell(d))
        d["nums"][0, 1, 85] = 0
        for kind in (3, 4, 8):
            d["kind"][0, 0] = kind
            self.assertIsNone(single_spell(d))

    def test_serialization(self):
        rng = np.random.default_rng(11)
        x = rng.normal(size=(120, 7)).astype("f")
        model = fit_forest(x, rng.choice([-1.0, 0.0, 1.0], len(x)), 12)
        packed = Forest(pack(model))
        np.testing.assert_allclose(packed.predict(x), model.predict(x), atol=1e-10)
        np.testing.assert_allclose(
            packed.predict(x[:1]), model.predict(x[:1]), atol=1e-10
        )

    def test_override_budget_and_privacy(self):
        class Encoder:
            def compare(self, x, base, moves):
                return moves

        class Scores:
            def predict(self, moves):
                return np.array([[0.1, 0.01]] * len(moves))

        c = Challenger.__new__(Challenger)
        c.extract = Encoder()
        c.forest = Scores()
        c.threshold = 0.05
        c.names = ["-"] + json.loads(Path("names.json").read_text())
        c.local = threading.local()
        for _ in range(2):
            c.new_game()
            r = self.row
            with self.assertRaises(ValueError):
                c.decide(dict(r, truth=[]))
            self.assertNotEqual(c.decide(r), r["base"])
            self.assertEqual(c.decide(r), r["base"])
        c.new_game()
        c.threshold = 0.15
        self.assertEqual(c.decide(self.row), self.row["base"])
        self.assertIsNone(c.local.override)

    def test_audit_rejects_undocumented_change(self):
        match = ("fresh.json", [1, 2], "standard", 11)
        end = {"winner": 0}
        games = [
            dict(
                seat=i,
                candidate_seat=i,
                seed=11,
                winner=0,
                end=end,
                error=None,
                override=None,
                stats=[{}, {}],
            )
            for i in range(2)
        ]
        deal = dict(
            file=match[0],
            pair=match[1],
            format=match[2],
            seed=11,
            games=games,
            teacher=end,
        )
        verify(deal, match, native_rival=True, intervention=True)
        games[1]["stats"][1]["changed"] = 1
        with self.assertRaises(ValueError):
            verify(deal, match, native_rival=True, intervention=True)
        games[1]["override"] = dict(actor=1, base=0, choice=1)
        verify(deal, match, native_rival=True, intervention=True)

    def test_two_overrides_use_the_same_teacher_result(self):
        deal = dict(
            seed=17,
            format="modern",
            file="fresh.json",
            pair=[3, 4],
            teacher={"winner": 1},
            games=[
                dict(
                    error=None,
                    winner=0,
                    override=dict(ask="Priority", estimated_gain=0.05),
                )
                for _ in range(2)
            ],
        )
        with TemporaryDirectory() as tmp:
            folder = Path(tmp)
            path = folder / "000.json"
            path.write_text(json.dumps(deal))
            counts, lines = changes(folder, {"count": 1}, 0.05)
            self.assertEqual([r["gain"] for r in lines], [1, -1])
            self.assertEqual(counts["all"]["net"], 0)
            with self.assertRaisesRegex(ValueError, "insufficient"):
                changes(folder, {"count": 1}, 0.06)
            deal["games"][0]["override"] = None
            path.write_text(json.dumps(deal))
            with self.assertRaisesRegex(ValueError, "without an override"):
                changes(folder, {"count": 1}, 0.05)
            deal["games"][0]["error"] = "failed"
            path.write_text(json.dumps(deal))
            self.assertEqual(changes(folder, {"count": 1}, 0.05), ({}, []))


if __name__ == "__main__":
    unittest.main()
