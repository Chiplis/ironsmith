"""Run from the v125 archive. Set JEPA_ROLLER for the native parity test."""

import json
import os
from pathlib import Path
import unittest

READY = Path("v125-64.pt").exists()
if READY:
    import numpy as np
    from jepa_worlds import Host, MODE, check_root, compare, measure, fingerprint
    from jepa_pairwise import (
        swap,
        fit,
        score,
        checked_gains,
        paired_targets,
        pack,
        Forest,
    )
    from jepa_world_play import select, selected, accept
    from jepa_world_arena import schedule
    from jepa_league import unused
    from jepa_boomerang import target, fury_target


@unittest.skipUnless(READY, "requires prepared v125 archive")
class WorldTests(unittest.TestCase):
    def test_order_and_tree_roundtrip(self):
        x = np.random.default_rng(2).normal(size=(110, 114)).astype("f")
        np.testing.assert_array_equal(x, swap(swap(x)))
        model = fit(x, np.eye(2)[np.arange(len(x)) % 2])
        frozen = Forest(pack(model))
        np.testing.assert_allclose(score(frozen, x), score(model, x))
        np.testing.assert_allclose(score(frozen, x), score(frozen, swap(x))[:, ::-1])
        with self.assertRaises(ValueError):
            swap(x[:, :3])

    def test_resampling_unit(self):
        np.testing.assert_allclose(paired_targets([1.0, 1.0, 0.0, -1.0]), [0.5, 0.25])
        self.assertFalse(accept(measure([dict(gain=1), dict(failed=True)])))
        self.assertFalse(accept(measure([dict(gain=1), dict(gain=1), dict(gain=-1)])))
        self.assertTrue(accept(measure([dict(gain=1), dict(gain=0)])))
        with self.assertRaises(ValueError):
            paired_targets([])

    def test_bad_labels(self):
        a = dict(ends=[dict(winner=1), dict(winner=0)], salt=13, gain=1)
        self.assertEqual(list(checked_gains(dict(actor=0), [a])), [1])
        for events in (
            [a, a],
            [dict(a, gain=0)],
            [dict(a, rejected="no")],
            [dict(a, ends=[dict(winner=0), dict(censored=True)])],
        ):
            with self.assertRaises(ValueError):
                list(checked_gains(dict(actor=0), events))

    def test_rotation(self):
        prior = unused()
        ids = [(file, j) for file, p, _ in prior for j in p]
        new = schedule(132500000, 1)
        self.assertEqual(len(set(ids)), 118)
        self.assertCountEqual(ids, [(r["file"], i) for r in new for i in r["pair"]])
        old = {(file, tuple(sorted(p))) for file, p, _ in prior}
        self.assertFalse(old & {(r["file"], tuple(sorted(r["pair"]))) for r in new})
        with self.assertRaises(ValueError):
            schedule(0, 0)

    def test_no_lookahead_or_cross_seat(self):
        calls = []

        class Policy:
            def propose(self, r):
                self.assertion(r)
                calls.append(r["turn"])
                return dict(choice=0)

            def assertion(self, r):
                if r["actor"] != 1:
                    raise AssertionError("other seat")

        def probe(p):
            if p["index"] == 1:
                return [dict(gain=0), dict(gain=0)]
            return [dict(gain=1), dict(gain=0)]

        rows = [
            dict(actor=i, turn=t) for i, t in [(0, 3), (1, 3), (1, 3), (1, 4), (1, 5)]
        ]
        plans = select(Policy(), rows, 1, probe)
        self.assertEqual(calls, [3, 4])
        self.assertEqual(selected(plans, "direct")["index"], 1)
        self.assertEqual(selected(plans, "checked")["index"], 3)
        self.assertIsNone(selected(plans[:1], "checked"))

    def test_reject_actual_state_or_changed_view(self):
        row = dict(actor=1, turn=3, ask="DeclareAttackers", x="040003010200", base=0)

        class Mock:
            def __init__(self, reply):
                self.reply = reply

            def ask(self, *args):
                return self.reply

        for m in (
            dict(node=0),
            dict(node=1, actor=0),
            dict(node=1, x=""),
            dict(node=1, truth=[]),
        ):
            with self.assertRaises(ValueError):
                compare(Mock({**row, **m}), row, 1, count=1)
        with self.assertRaises(ValueError):
            fingerprint(dict(row, truth=[]))
        response = compare(Mock(dict(row, node=3, base=1)), row, 1, count=1)
        self.assertEqual(measure(response)["rejected"], 2)

    @unittest.skipUnless(os.getenv("JEPA_ROLLER"), "requires compiled world actor")
    def test_native_sampled_roll_matches_original_branches(self):
        original = Host("train.json", [36, 39], "115", MODE)
        fast = Host(
            "train.json", [36, 39], "115", MODE, actor=os.environ["JEPA_ROLLER"]
        )
        try:
            row = original.ask("start", 131001616, 2)
            for _ in range(48):
                row = original.ask("play", row["base"])
            check_root(row, fast.ask("seek", 131001616, 2, 48))
            self.assertIn("error", fast.ask("roll", row["base"], 0, 12))
            world = original.ask("world", 47, {})
            twin = fast.ask("world", 47, {})
            check_root(world, twin)
            self.assertEqual(world["x"], row["x"])
            for pick in (row["base"], 1 if row["base"] == 0 else 0):
                u = original.ask("branch", pick, world["node"])
                while "x" in u:
                    u = original.ask("branch", u["base"], u["node"])
                v = fast.ask("roll", pick, twin["node"], 12)
                for k in ("life", "turn", "winner"):
                    self.assertEqual(u[k], v[k])
        finally:
            original.close()
            fast.close()

    @unittest.skipUnless(os.getenv("JEPA_ROLLER"), "requires compiled world actor")
    def test_fury_recreates_discovery(self):
        h = Host("train.json", [87, 85], "115", MODE, actor=os.environ["JEPA_ROLLER"])
        try:
            r = h.ask("seek", 131008888, 2, 39)
            names = ["unknown"] + json.loads(Path("names.json").read_text())
            self.assertEqual(r["base"], 2)
            self.assertEqual(fury_target(None, r, names), 0)
            self.assertIsNone(fury_target(None, dict(r, base=0), names))
            names[names.index("Fury")] = "other"
            self.assertIsNone(fury_target(None, r, names))
            with self.assertRaises(ValueError):
                fury_target(None, dict(r, truth=[]), names)
        finally:
            h.close()

    @unittest.skipUnless(os.getenv("JEPA_ROLLER"), "requires compiled world actor")
    def test_boomerang_recreates_discovery(self):
        h = Host("train.json", [16, 64], "115", MODE, actor=os.environ["JEPA_ROLLER"])
        try:
            prev = h.ask("seek", 131001414, 2, 102)
            r = h.ask("seek", 131001414, 2, 103)
            names = ["unknown"] + json.loads(Path("names.json").read_text())
            self.assertEqual(target(prev, r, names), 2)
            self.assertIsNone(target(dict(prev, actor=0), r, names))
            self.assertIsNone(target(prev, dict(r, base=2), names))
            self.assertIsNone(target(dict(prev, base=0), r, names))
        finally:
            h.close()


if __name__ == "__main__":
    unittest.main()
