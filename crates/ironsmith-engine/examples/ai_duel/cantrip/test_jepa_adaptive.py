"""Run from the prepared v125 directory with JEPA_ROLLER set to actor-adaptive."""

import os
import unittest
from copy import deepcopy
from pathlib import Path
from unittest.mock import patch

READY = Path("v125-64.pt").is_file()
if READY:
    import json
    import numpy as np
    import torch
    from jepa_adaptive import AdaptivePlayer, simulate, unresolved
    from jepa_adaptive_arena import validate
    from jepa_intervene import MODE
    from jepa_pairwise import swap
    from jepa_source import (
        TargetMemory,
        context,
        source_key,
        ACTIVATE,
        PENDING_ACTIVATION,
        PENDING_CAST,
        OBJECT,
        TRIGGER,
        UNKNOWN,
    )
    from jepa_source_history import adjacent
    from jepa_worlds import Host, measure, finish_pair

ROOT = dict(actor=1, turn=3, ask="DeclareAttackers", x="040003010200", base=0, node=0)


class Roller:
    def __init__(self):
        self.calls = []
        self.world = 0

    def ask(self, command, *args):
        self.calls.append((command, args))
        if command == "world":
            self.world += 1
            return dict(ROOT, node=self.world)
        if command == "roll_save":
            move, node, horizon = args
            if horizon != 6:
                raise AssertionError
            if move == 0:
                return dict(winner=0, turn=6)
            return dict(censored=True, node=node + 10, turn=10)
        if command == "resume":
            node, extra = args
            if extra == 6:
                if node == 13:
                    return dict(censored=True, node=23, turn=16)
                return dict(winner=1 if node == 11 else 0, turn=14)
        raise AssertionError((command, args))


@unittest.skipUnless(READY, "requires Cantrip v125")
class AdaptiveTests(unittest.TestCase):
    def test_only_unfinished_sides_and_early_accept(self):
        h = Roller()
        s = simulate(h, ROOT, 1)
        validate(ROOT, s)
        self.assertEqual([stage["horizon"] for stage in s], [6, 12])
        self.assertEqual(measure(s[0]["attempts"])["censored"], 3)
        self.assertEqual(measure(s[1]["attempts"])["net"], 1)
        self.assertEqual(
            [a for c, a in h.calls if c == "resume"], [(11, 6), (12, 6), (13, 6)]
        )
        self.assertNotIn("node", s[1]["attempts"][2]["ends"][1])

    def test_incomplete_rejected_failed_or_harmful(self):
        pending = dict(ends=[dict(censored=True), dict(winner=1)])
        self.assertFalse(unresolved([pending, dict(rejected="no sample")]))
        self.assertFalse(unresolved([pending, pending, dict(failed=True)]))
        self.assertFalse(unresolved([pending, pending, dict(gain=-0.5)]))
        self.assertTrue(unresolved([pending, dict(gain=0), dict(gain=0)]))
        with self.assertRaises(ValueError):
            finish_pair(dict(ends=[dict(winner=0, censored=True), dict(winner=1)]), 0)

    def test_hard_cap_without_pseudo_labels(self):
        class Slow(Roller):
            def ask(self, command, *args):
                if command == "resume":
                    node, n = args
                    return dict(
                        censored=True, node=node + 10, turn=16 if n == 6 else 28
                    )
                return super().ask(command, *args)

        s = simulate(Slow(), ROOT, 1)
        self.assertEqual([stage["horizon"] for stage in s], [6, 12, 24])
        self.assertEqual(measure(s[-1]["attempts"])["complete"], 0)
        validate(ROOT, s)
        with self.assertRaises(ValueError):
            validate(ROOT, s[:-1])

    def test_audit_rejects_relabeling_and_resampling(self):
        s = simulate(Roller(), ROOT, 1)
        with self.assertRaises(ValueError):
            validate(ROOT, [dict(horizon=6, attempts=s[0]["attempts"][:1])])
        bad = deepcopy(s)
        bad[1]["attempts"][0]["ends"][0]["turn"] = 7
        with self.assertRaises(ValueError):
            validate(ROOT, bad)
        bad = deepcopy(s)
        bad[1]["attempts"][0]["salt"] += 1
        with self.assertRaises(ValueError):
            validate(ROOT, bad)

    def test_live_budget_and_seat(self):
        class Policy:
            def propose(self, row, prev):
                return dict(turn=row["turn"], choice=1)

        p = AdaptivePlayer(Policy(), 1)
        h = Roller()
        for row in (dict(ROOT, truth=[]), dict(ROOT, node=1), dict(ROOT, actor=0)):
            with self.assertRaises(ValueError):
                p.decide(h, row)
        self.assertEqual(p.decide(h, ROOT), 1)
        self.assertEqual(p.decide(h, dict(ROOT, turn=4)), 0)
        p.new_game()
        with patch(
            "jepa_adaptive.simulate", return_value=[dict(attempts=[dict(gain=0)])]
        ) as probe:
            for t in (3, 3, 4, 5):
                self.assertEqual(p.decide(h, dict(ROOT, turn=t)), 0)
            self.assertEqual(probe.call_count, 2)

    def test_history_restrictions(self):
        r = dict(ROOT, ask="ChooseTarget")
        p = dict(ROOT, ask="Priority")
        for prev in (None, ROOT, dict(p, turn=2), dict(p, actor=0)):
            self.assertIsNone(adjacent(r, prev))
        with self.assertRaises(ValueError):
            adjacent(r, dict(p, truth=[]))
        self.assertNotIn("winner", adjacent(r, dict(p, winner=0)))

    def test_activation_index_and_explicit_trigger(self):
        r = dict(ROOT, ask="ChooseTarget")
        p = dict(ROOT, ask="Priority")
        d = dict(
            kind=np.array([[1, 7, 3]]),
            ptrs=np.full((1, 3, 4), 255),
            card=np.array([[0, 0, 42]]),
            nums=np.zeros((1, 3, 96)),
            cats=np.zeros((1, 3, 9)),
        )
        d["cats"][0, 2, 2] = 1
        d["cats"][0, 1, 8] = ACTIVATE
        d["ptrs"][0, 1, 0] = 2
        d["nums"][0, 1, 11] = 3 / 8
        with patch("jepa_source.unpack", return_value=d):
            self.assertEqual(source_key(r, p, d), (42, PENDING_ACTIVATION, 1, 3))
            d["ptrs"][0, 0, 3] = 2
            d["nums"][0, 2, 86] = 1
            self.assertEqual(source_key(r, p, d), (42, TRIGGER, 1, 0))
            d["kind"][0, 2] = 4
            self.assertEqual(source_key(r, p, d), UNKNOWN)

    def test_source_mask_and_symmetry(self):
        x = np.random.default_rng(3).normal(size=(1, 114)).astype("f")
        k = np.asarray([[19, 1, 1, 0, 0]], dtype="f")
        sides = np.zeros((1, 2, 19), dtype="f")
        sides[0, 1, 0] = 4
        state = dict(
            features=torch.from_numpy(x),
            sides=torch.from_numpy(sides),
            keys=torch.from_numpy(k),
            labels=torch.tensor([[1.0, 0.0]]),
        )
        mem = TargetMemory(state)
        prior = np.asarray([[0.1, 0.2]])
        direct = mem.predict(prior, x, k, sides)
        np.testing.assert_allclose(direct, [[0.55, 0.10]])
        reverse = mem.predict(prior[:, ::-1], swap(x), k, sides[:, ::-1])
        np.testing.assert_allclose(direct, reverse[:, ::-1])
        for j in (0, 1, 2, 3):
            different = k.copy()
            different[0, j] += 1
            np.testing.assert_allclose(mem.predict(prior, x, different, sides), prior)
            np.testing.assert_allclose(
                mem.predict(prior, x, different, sides, False), direct
            )
        with self.assertRaises(ValueError):
            TargetMemory(dict(state, labels=torch.tensor([[1.0, 0.5]])))

    @unittest.skipUnless(os.getenv("JEPA_ROLLER"), "requires native host")
    def test_native_resume_matches_uninterrupted(self):
        h = Host("train.json", [36, 39], "115", MODE, actor=os.environ["JEPA_ROLLER"])
        try:
            r = h.ask("seek", 131001616, 2, 48)
            w = h.ask("world", 47, {})["node"]
            self.assertIn("error", h.ask("roll_save", 0, 0, 1))
            for args in ((0, 1), (w, 1), (w, 0), (w, 153)):
                self.assertIn("error", h.ask("resume", *args))
            for pick in (0, 1):
                first = h.ask("roll_save", pick, w, 0)
                self.assertTrue(first["censored"])
                second = h.ask("resume", first["node"], 1)
                short = h.ask("roll", pick, w, 1)
                self.assertEqual(
                    {k: v for k, v in second.items() if k != "node"}, short
                )
                result = h.ask("resume", first["node"], 12)
                self.assertEqual(result, h.ask("roll", pick, w, 12))
                self.assertIn("winner", result)
            h.ask("play", r["base"])
            self.assertIn("error", h.ask("resume", first["node"], 2))
        finally:
            h.close()

    @unittest.skipUnless(os.getenv("JEPA_ROLLER"), "requires native host")
    def test_native_source_and_controller(self):
        names = ["unknown"] + json.loads(Path("names.json").read_text())
        h = Host("train.json", [16, 64], "115", MODE, actor=os.environ["JEPA_ROLLER"])
        try:
            prev = h.ask("seek", 131001414, 2, 102)
            r = h.ask("seek", 131001414, 2, 103)
            keys, sides = context(r, prev, [2])
            self.assertEqual(names[int(keys[0, 0])], "Boomerang Basics")
            self.assertEqual(keys[0, 1], PENDING_CAST)
            np.testing.assert_array_equal(sides[0, :, 3], [2, 1])
            self.assertEqual(context(r, None, [2])[0][0, 0], 0)
            self.assertEqual(context(r, dict(prev, actor=0), [2])[0][0, 0], 0)
        finally:
            h.close()
        h = Host("train.json", [87, 85], "115", MODE, actor=os.environ["JEPA_ROLLER"])
        try:
            r = h.ask("seek", 131008888, 2, 39)
            keys, sides = context(r, dict(prev, actor=r["actor"], turn=r["turn"]), [0])
            self.assertEqual(names[int(keys[0, 0])], "Fury")
            self.assertEqual(keys[0, 1], OBJECT)
            self.assertEqual(sides[0, 0, 1], 0)
            self.assertEqual(sides[0, 1, 3], 2)
        finally:
            h.close()


if __name__ == "__main__":
    unittest.main()
