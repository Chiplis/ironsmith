"""Paired extra opportunities and preservation of the main search."""

from collections import Counter
from copy import deepcopy
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock, patch
import os
import unittest

if Path("v125-64.pt").exists():
    import numpy as np
    from jepa_windows import candidates, salts, verify, Windows, Raters
    from jepa_coverage import report
    from jepa_campaign_report import policy_pair
    from jepa_worlds import fingerprint, Host, MODE, read
    from jepa_turn import tempo_options, TurnPlanner
    from jepa_match import Watch


@unittest.skipUnless(Path("v125-64.pt").exists(), "requires prepared Cantrip archive")
class TestWindows(unittest.TestCase):
    def setUp(self):
        self.row = dict(turn=5, ask="Priority", actor=1, base=1, x="04")
        self.pilot = SimpleNamespace(
            policy=SimpleNamespace(cfg={"first": 1}, names=[]),
            cost=Counter(),
            seat=1,
            done=lambda: False,
            decide=Mock(return_value=1),
            formation=[],
            pending=None,
            follow_through=-1,
            exhausted_turn=None,
            probes=[],
        )
        self.host = Mock()
        self.host.ask.return_value = [dict(turn=6), dict(turn=6)]
        self.raters = Mock()
        self.raters.score.return_value = dict(
            guide=[0.4, 0.46], joint=[0.4, 0.5], values=[0.4, 0.48]
        )
        self.player = Windows(self.pilot, self.raters)

    def decide(self, role="land", index=20):
        with patch("jepa_windows.candidates", return_value=(role, [2])), patch(
            "jepa_windows.describe", return_value="visible"
        ):
            return self.player.decide(self.host, self.row, None, index)

    def test_independent_budget_and_evidence(self):
        self.assertEqual(self.decide(), 2)
        self.assertEqual(self.pilot.probes, [])
        self.assertEqual(self.pilot.cost["window_changes"], 1)
        probe = self.player.probes[0]
        verify(probe)
        keys = salts(fingerprint(self.row))
        self.assertNotEqual(keys[0], keys[1])
        for i, call in enumerate(self.host.ask.call_args_list):
            self.assertEqual(call.args, ("opposed", keys[i], [1, 2], 0, {}))
        self.assertEqual(self.decide(index=21), 1)
        self.assertEqual(self.host.ask.call_count, 2)
        bad = deepcopy(probe)
        bad["trials"][1] = bad["trials"][0]
        with self.assertRaises(ValueError):
            verify(bad)
        bad = deepcopy(probe)
        bad["trials"][0]["joint"][0] = 1
        with self.assertRaises(ValueError):
            verify(bad)
        bad = deepcopy(probe)
        bad["chosen"] = 1
        with self.assertRaises(ValueError):
            verify(bad)

    def test_never_overrule_primary_or_pending(self):
        self.pilot.decide.return_value = 3
        self.assertEqual(self.decide(), 3)
        self.pilot.decide.return_value = 1
        self.pilot.pending = {"chosen": 1}
        self.assertEqual(self.decide(), 1)
        self.pilot.pending = None
        self.pilot.follow_through = 5
        self.assertEqual(self.decide(), 1)
        self.host.ask.assert_not_called()
        self.assertFalse(self.player.probes)

    def test_replay_retains_primary_trace(self):
        self.pilot.probes.append(
            dict(
                index=20,
                chosen=1,
                choices=[1, 3],
                turn=5,
                ask="Priority",
                observation=fingerprint(self.row),
            )
        )
        self.assertEqual(self.decide(), 2)
        p = self.player.probes[0]
        verify(p)
        self.assertEqual(p["primary"]["choices"], [1, 3])
        self.pilot.probes[0]["chosen"] = 3
        with self.assertRaises(ValueError):
            _ = self.player.probes

    def test_incomplete_information_cannot_authorize(self):
        self.host.ask.side_effect = [[{}, {}], dict(error="face-down public zone")]
        self.assertEqual(self.decide(), 1)
        self.assertEqual(self.host.ask.call_count, 2)
        p = self.player.probes[0]
        verify(p)
        p["chosen"] = 2
        with self.assertRaises(ValueError):
            verify(p)
        for key in ("seed", "end", "truth", "winner", "sampled_opponent"):
            with self.assertRaises(ValueError):
                candidates(dict(self.row, **{key: 0}))

    def test_disagreement_and_pass(self):
        self.raters.score.side_effect = [
            dict(values=[0.1, 0.6], guide=[0.1, 0.6]),
            dict(values=[0.5, 0.48], guide=[0.5, 0.48]),
        ]
        self.assertEqual(self.decide("pass"), 1)
        self.assertEqual(self.host.ask.call_args.args[0], "conditioned")
        verify(self.player.probes[0])

    def test_unaligned_states(self):
        r = Raters.__new__(Raters)
        with self.assertRaisesRegex(ValueError, "unaligned"):
            r.score([dict(turn=6), dict(turn=7)], 1, "land")

    def test_distinct_deals_and_terminals(self):
        r = report(
            [
                dict(
                    deal=74,
                    gain=1,
                    guide=False,
                    resources=False,
                    role="land",
                    extra=True,
                    delta=d,
                )
                for d in (None, 0.02, 0.05)
            ]
        )
        self.assertEqual(r["extra"]["rescues"], 3)
        self.assertEqual(r["extra"]["rescued_deals"], 1)
        self.assertEqual(r["land"]["paired"]["pairs"], 2)
        self.assertEqual(r["land"]["recommended"]["pairs"], 1)

    @unittest.skipUnless(
        os.getenv("JEPA_WINDOWS_RUN"), "requires training trajectories"
    )
    def test_real_window_and_unmodified_opponent(self):
        root = Path(os.environ["JEPA_WINDOWS_RUN"])
        game = read(root / "card-games-0" / "0000.json.gz")[0]
        entry = next(b for b in game["branches"] if b["turn"] == 1)
        obs = entry["rows"][0]
        role, new = candidates(obs)
        self.assertEqual(role, "land")
        self.assertIn(entry["other"], new)
        self.assertFalse(set(new).intersection(tempo_options(obs, True)))
        cfg = dict(
            profile="resources",
            value="both",
            condition=True,
            segments=True,
            windows=True,
            first=1,
            asks=[],
            budget=64,
            margin=0.029,
            width=0,
            horizon=0,
            legacy=False,
        )
        planner = TurnPlanner(root, cfg)
        model = planner.new(obs["actor"])
        native = Host(
            "train.json", game["pair"], "115", MODE, actor=root / "actor-segments"
        )
        try:
            host = Watch(native, segments=True)
            row = host.ask("start", game["seed"], 2)
            for _ in range(entry["index"]):
                row = host.ask("play", row["base"])
            self.assertEqual(fingerprint(row), fingerprint(obs))
            choice = model.decide(host, row, None, entry["index"])
            p = model.probes[-1]
            self.assertEqual(choice, p["chosen"])
            self.assertEqual(p["extra_window"], "land")
            self.assertEqual(sum("joint" in t for t in p["trials"]), 2)
            verify(p, row)
            with self.assertRaises(ValueError):
                verify(p, dict(row, base=entry["other"]))
            self.assertNotIn("sampled_opponent", host.ask("play", choice))
        finally:
            native.close()
