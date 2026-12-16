"""Safety and matching tests for development-only extra search."""

from pathlib import Path
from types import SimpleNamespace
import unittest
from unittest.mock import patch, Mock

if Path("v125-64.pt").exists():
    from jepa_spare import Spare, LIMIT
    from jepa_spare_duels import Live, prefix, report, Replay, signature


@unittest.skipUnless(Path("v125-64.pt").exists(), "requires prepared Cantrip archive")
class TestSpare(unittest.TestCase):
    def setUp(self):
        self.row = dict(turn=2, ask="Priority", x="040000000500", actor=0, base=1)
        self.main = SimpleNamespace(
            policy=SimpleNamespace(names=[], cfg={"first": 1}),
            probes=[],
            cost={},
            seat=0,
            done=lambda: False,
            formation=[],
            beam=[],
            pending=None,
            intent=None,
            follow_through=-1,
            exhausted_turn=None,
            decide=Mock(return_value=1),
        )
        self.host = Mock()
        self.weights = dict(depth=5, adaptive=False, weights=[[0, 0, 0]] * 5)
        self.player = Spare(self.main, None, self.weights)
        for name, value in (
            ("options", ([0], "cast", [3], [0, 3, 2, 4])),
            ("describe", "card"),
        ):
            mock = patch("jepa_spare." + name, return_value=value)
            self.addCleanup(mock.stop)
            mock.start()

    def choose(self, index=1):
        return self.player.decide(self.host, self.row, None, index)

    def trace(self, *values):
        return dict(
            x=[[[v] * 3] * 5 for v in values],
            end=[[False] * 5 for _ in values],
            stopped=None,
        )

    def test_uncertain_and_known_failures_do_not_change_a_move(self):
        self.host.sample.return_value = dict(error="revealed hand")
        self.assertEqual(self.choose(), 1)
        self.assertEqual(self.host.sample.call_count, 1)
        self.row["turn"] += 1
        self.host.sample.side_effect = [
            self.trace(0.5, 0.6, 0.7, 0.8),
            self.trace(0.5, 0.41, 0.4, 0.48),
        ]
        self.assertEqual(self.choose(2), 1)
        self.player.audit()

    def test_disjoint_menu_two_votes_and_no_repeated_role(self):
        def search(*args):
            self.main.probes.append(dict(choices=[1, 2]))
            return 1

        self.main.decide.side_effect = search
        self.host.sample.return_value = self.trace(0.4, 0.5, 0.45)
        self.assertEqual(self.choose(), 3)
        self.assertEqual(self.choose(2), 1)
        self.assertEqual(self.main.cost, {})
        self.assertEqual(self.host.sample.call_count, 2)
        for call in self.host.sample.call_args_list:
            self.assertEqual(call.args[1], [1, 3, 4])
            self.assertEqual(call.args[3], {})
        self.player.audit()
        self.player.extra[0]["chosen"] = 4
        with self.assertRaises(ValueError):
            self.player.audit()

    def test_no_interference(self):
        self.main.decide.return_value = 2
        self.assertEqual(self.choose(), 2)
        self.main.decide.return_value = 1
        for attr, active in (
            ("pending", {}),
            ("formation", [1]),
            ("intent", {}),
            ("beam", [2]),
            ("follow_through", 2),
            ("exhausted_turn", 2),
        ):
            old = getattr(self.main, attr)
            setattr(self.main, attr, active)
            self.assertEqual(self.choose(), 1)
            setattr(self.main, attr, old)
        self.row["x"] = "040000000501"
        self.assertEqual(self.choose(), 1)
        self.player.extra = [{}] * LIMIT
        self.row["x"] = "040000000500"
        self.assertEqual(self.choose(), 1)
        self.host.sample.assert_not_called()

    def test_history_only_from_acting_seat(self):
        self.player.prior = Mock()
        self.player.prior.predict.return_value = dict(
            mode="history", frames=[], weights={"card": 2}
        )
        self.host.sample.return_value = self.trace(0.5, 0.5, 0.5, 0.5)
        self.assertEqual(self.choose(), 1)
        self.assertEqual(self.host.sample.call_args.args[3], {"card": 2})
        for key in ("seed", "truth", "end", "winner", "sampled_opponent", "label"):
            with self.assertRaises(ValueError):
                self.player.decide(self.host, dict(self.row, **{key: 0}), None, 2)
        with self.assertRaises(ValueError):
            self.player.decide(self.host, dict(self.row, actor=1), None, 2)

    def test_shadow_and_tape_reject_divergence(self):
        live = Live.__new__(Live)
        live.shadow = Mock()
        live.shadow.ask.return_value = self.row
        live.queue = [("play", [2], ("mismatch",))]
        with self.assertRaises(ValueError):
            live.sample(self.row, [1, 2], 3, {})
        h = Replay.__new__(Replay)
        h.commands = iter([[signature("conditioned", 1, [1, 2]), {}]])
        with self.assertRaises(ValueError):
            h.ask("conditioned", 1, [1, 3])

    def test_replay_enters_live_mode_once(self):
        h = Replay.__new__(Replay)
        h.streaming = False
        h.host = Mock()
        h.ask("start", 10, 2)
        h.ask("play", 4)
        h.ask("finish", 1)
        h.ask("play", 2)
        self.assertEqual(
            [c.args for c in h.host.ask.call_args_list],
            [("start", 10, 2), ("finish", 4), ("play", 1), ("play", 2)],
        )

    def test_prefix_and_deal_pairing(self):
        override = dict(index=3, choices=[0, 2], chosen=2)
        revised = dict(extra=[override], changes=[dict(index=3)])
        prefix(dict(changes=[]), revised)
        with self.assertRaises(ValueError):
            prefix(dict(changes=[dict(index=3)]), revised)
        rows = [
            dict(
                deal=i,
                seat=s,
                control=dict(error=False, win=0),
                history=dict(error=False, win=s),
                uniform=dict(error=False, win=1 - s),
            )
            for i in range(48)
            for s in (0, 1)
        ]
        self.assertEqual(report(rows)["primary"]["interval95"], [0, 0])
        with self.assertRaises(ValueError):
            report(rows[:-1])
