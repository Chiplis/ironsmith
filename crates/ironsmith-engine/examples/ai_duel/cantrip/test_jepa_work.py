from collections import Counter, deque
from types import SimpleNamespace
import unittest
from jepa_work import BoundedPilot, Decision, Exhausted, LIMIT_REPLY


def reply(n, value):
    return dict(activations=n, reply=value, exhausted=value == LIMIT_REPLY)


class Host:
    def __init__(self, *responses):
        self.responses = iter(responses)
        self.queries = []

    def ask(self, cmd, n, request):
        self.queries.append([cmd, n, request])
        return next(self.responses)


class Pilot:
    policy = SimpleNamespace(cfg=dict(profile="resources", condition=True))

    def __init__(self):
        self.cost = Counter(paired=2)
        self.formation = deque()
        self.pending = None
        self.follow_through = 0
        self.exhausted_turn = None
        self.probes = []

    def done(self):
        return len(self.probes) >= 1

    def decide(self, h, row, prev, index):
        self.probes.append(
            dict(
                index=index,
                turn=row["turn"],
                ask="Priority",
                observation="id",
                choices=[1, 0],
                names=["pass", "land"],
                chosen=0,
                trials=[],
            )
        )
        self.probes[-1]["trials"].append(h.ask("lines", 5, [1, 0], 1, {}, 3))
        self.cost["overrides"] += 1
        self.formation.append(1)
        self.pending = {"chosen": 0}
        self.follow_through = 12
        self.probes[-1]["trials"].append(h.ask("conditioned", 6, [1, 0], 1, {}))
        return 0


class Meter(unittest.TestCase):
    def test_same_limit_across_calls(self):
        h = Host(reply(3, ["a"]), reply(1, ["b"]))
        p = BoundedPilot(Pilot(), 4)
        self.assertEqual(p.decide(h, {"turn": 3, "base": 1}, None, 17), 0)
        self.assertEqual(p.probes[-1]["trials"], [["a"], ["b"]])
        self.assertEqual([q[:2] for q in h.queries], [["measure", 4], ["measure", 1]])
        self.assertEqual(p.log[0]["activations"], 4)
        self.assertFalse(p.log[0]["exhausted"])

    def test_underfunded_second_draw(self):
        h = Host(reply(3, ["a"]), reply(0, LIMIT_REPLY))
        p = BoundedPilot(Pilot(), 3)
        self.assertEqual(p.decide(h, {"turn": 3, "base": 1}, None, 17), 1)
        self.assertTrue(p.done())
        self.assertEqual(p.probes[0]["chosen"], 1)
        self.assertFalse(p.probes[0]["trials"])
        self.assertTrue(p.log[0]["exhausted"])
        self.assertIsNone(p.pilot.pending)
        self.assertFalse(p.pilot.formation)
        self.assertEqual(p.pilot.exhausted_turn, 3)
        self.assertEqual(p.pilot.follow_through, 0)
        self.assertEqual(p.cost, Counter({"paired": 2, "mana forecast work limit": 1}))

    def test_no_accidental_live_play(self):
        h = Host(reply(0, LIMIT_REPLY))
        d = Decision(h, 0)
        for cmd in (
            "start",
            "watch",
            "branch",
            "play",
            "finish",
            "path_begin",
            "path_until",
        ):
            with self.assertRaises(ValueError):
                d.ask(cmd)
        for _ in range(2):
            with self.assertRaises(Exhausted):
                d.ask("conditioned", 1, [1, 0], 0, {})
        self.assertEqual(len(h.queries), 1)

    def test_malformed_actor_and_bad_limits(self):
        for value in (True, -1, 1.5, 2**64):
            with self.assertRaises(ValueError):
                Decision(None, value)
        for r in (
            {},
            [],
            reply(-1, []),
            reply(True, []),
            reply(11, []),
            reply(9, LIMIT_REPLY),
            dict(reply(10, []), exhausted=True),
            dict(reply(10, LIMIT_REPLY), exhausted=False),
        ):
            with self.assertRaises(ValueError):
                Decision(Host(r), 10).ask("lines")

    def test_unavailable_is_not_exhaustion(self):
        issue = {"error": "sample changed observation"}
        d = Decision(Host(reply(0, issue), reply(0, ["ok"])), 0)
        self.assertEqual(d.ask("conditioned"), issue)
        self.assertEqual(d.ask("conditioned"), ["ok"])
        self.assertFalse(d.exhausted)


if __name__ == "__main__":
    unittest.main()
