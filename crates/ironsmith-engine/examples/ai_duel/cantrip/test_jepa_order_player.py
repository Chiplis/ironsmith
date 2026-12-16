"""Regression tests for first-draw order, sharing and independent replay."""

import unittest
from copy import deepcopy
import itertools
from jepa_order_player import (
    decision,
    projection,
    prefix,
    cost,
    rate,
    sample_rng,
    UNSAMPLEABLE,
)
from jepa_order_duels import consistency, Native, same_game
from jepa_symmetric import verdict


def simulate(arm, values):
    t = []
    moves = [4, 7, 2][: len(values[0])]
    for v in values:
        answer = decision(arm, t, moves)
        if answer is not None:
            return answer
        t.append({"values": v})
    return decision(arm, t, moves)


def probe(first, second):
    rng = sample_rng("abc")
    trials = []
    for v in (first, second):
        trace = dict(
            x=[[[a] * 3] for a in v],
            end=[[False] for _ in v],
            work=[1] * len(v),
            stopped="rollout work limit",
        )
        trials.append(rate(dict(trace=trace, salt=rng.getrandbits(56)), len(v), None))
    return dict(
        observation="abc",
        index=4,
        turn=3,
        ask="Priority",
        choices=[4, 7],
        names=["a", "b"],
        hand_history={"mode": "model"},
        trials=trials,
        chosen=decision("symmetric", trials, [4, 7]),
    )


def game(p):
    return dict(
        probes=[p],
        cost=cost([p]),
        seed=1,
        seat=0,
        prompts=16,
        changes=[],
        end={"winner": 0},
    )


class TestOrder(unittest.TestCase):
    def test_reversed_worlds(self):
        pair = ([0.5, 0.5], [0.5, 0.6])
        self.assertEqual(simulate("original", pair), 4)
        self.assertEqual(simulate("original", pair[::-1]), 7)
        for order in (pair, pair[::-1]):
            self.assertEqual(simulate("symmetric", order), 7)

    def test_pair_rule_and_multiple_choices(self):
        for a, b in itertools.product([-0.3, -0.009, 0.0, 0.015, 0.04, 0.11], repeat=2):
            rows = [[0.5, 0.5 + a], [0.5, 0.5 + b]]
            expected = 7 if verdict([a, b], 2) == "change" else 4
            self.assertEqual(simulate("symmetric", rows), expected)
            self.assertEqual(simulate("symmetric", rows[::-1]), expected)
        self.assertEqual(simulate("symmetric", [[0.5, 0.4, 0.5], [0.5, 0.95, 0.58]]), 2)
        self.assertEqual(simulate("symmetric", [[0.5, 0.48, 0.47]]), 4)
        self.assertIsNone(simulate("symmetric", [[0.5, 0.48, 0.499]]))

    def test_errors(self):
        failure = {"error": "budget"}
        draw = {"values": [0.3, 0.31]}
        self.assertIsNone(decision("symmetric", [failure, draw, failure], [4, 7]))
        self.assertEqual(
            decision("symmetric", [failure, draw, failure, failure], [4, 7]), 4
        )
        self.assertEqual(
            decision(
                "symmetric", [failure, draw, failure, {"values": [0.3, 0.38]}], [4, 7]
            ),
            7,
        )
        for err in (*UNSAMPLEABLE, "long priority window"):
            self.assertEqual(decision("symmetric", [draw, {"error": err}], [4, 7]), 4)
        for values in ([0.5, float("nan")], [0.2], [0.3, 1.4]):
            with self.assertRaises(ValueError):
                decision("symmetric", [{"values": values}], [4, 7])

    def test_projection(self):
        a = game(probe([0.5, 0.5], [0.5, 0.55]))
        b = projection(a, None)
        self.assertEqual(len(b["probes"][0]["trials"]), 1)
        self.assertEqual(len(a["probes"][0]["trials"]), 2)
        self.assertEqual(consistency({"symmetric": a, "original": b}, None), (1, None))
        bad = deepcopy(b)
        bad["probes"][0]["hand_history"]["mode"] = "changed"
        with self.assertRaises(ValueError):
            consistency({"symmetric": a, "original": bad}, None)
        c = game(probe([0.5, 0.5], [0.5, 0.61]))
        self.assertIsNone(projection(c, None))
        self.assertEqual(consistency({"symmetric": c, "original": b}, None), (1, 4))

    def test_damage(self):
        for k, v in (("salt", 169), ("values", [0.91, 0.1])):
            p = probe([0.5, 0.5], [0.5, 0.6])
            p["trials"][0][k] = v
            with self.assertRaises(ValueError):
                prefix("symmetric", p, None)
        p = probe([0.5, 0.5], [0.5, 0.6])
        p["trials"].pop()
        with self.assertRaises(ValueError):
            prefix("symmetric", p, None)

    def test_native(self):
        class Host:
            def ask(self, cmd, *a):
                return cmd

        n = Native(Host())
        self.assertEqual(n.ask("start"), "start")
        with self.assertRaises(ValueError):
            n.ask("path_begin")
        self.assertEqual(n.ask("play"), "finish")
        self.assertEqual(n.ask("play"), "play")
        a = game(probe([0.5, 0.5], [0.5, 0.55]))
        b = deepcopy(a)
        same_game(a, b)
        b["end"]["winner"] = 1
        with self.assertRaises(ValueError):
            same_game(a, b)
