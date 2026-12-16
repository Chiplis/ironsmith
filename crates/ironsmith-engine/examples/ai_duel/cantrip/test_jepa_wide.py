"""Checks on first-turn stopping, broader menus and common-prefix replay."""

import os
import json
from copy import deepcopy
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch, Mock
import unittest
import numpy as np
from jepa_wide import Wide, verify, reuse, first, tied
from jepa_screen_native import resume
from jepa_worlds import read
from jepa_path_player import verify as verify_base

W = dict(depth=5, adaptive=False, weights=np.zeros((5, 3)).tolist())


def terminal(n=1):
    return dict(
        boundaries=[[dict(winner=1, turn=3), dict(winner=0, turn=3)] for _ in range(n)],
        stopped=None,
    )


def near(value):
    return dict(
        x=[[[0.4] * 3], [[value] * 3]], end=[[False], [False]], stopped="paused"
    )


class WideTest(unittest.TestCase):
    def setUp(self):
        self.row = dict(actor=0, turn=3, ask="Priority", x="04", base=0)
        self.search = SimpleNamespace(names=[], encoder=None, weights=W)
        self.host = Mock()
        self.host.ask.return_value = terminal()
        self.p = Wide(self.search, 0)
        for target, kw in [
            ("jepa_path_player.describe", dict(return_value="first")),
            ("jepa_wide.describe", dict(return_value="extra")),
        ]:
            ctx = patch(target, **kw)
            ctx.start()
            self.addCleanup(ctx.stop)

    def move(self, main, other, index=0):
        with patch("jepa_wide.candidates", return_value=("pass", other)), patch(
            "jepa_path_player.tempo_options", return_value=main
        ):
            return self.p.decide(self.host, self.row, None, index)

    def data(self):
        return dict(probes=self.p.probes, cost=dict(self.p.cost))

    def test_extra_pair_and_budget(self):
        self.assertEqual(self.move([], [2]), 2)
        self.assertEqual(self.move([], [2], 1), 0)
        self.assertEqual(self.host.ask.call_count, 2)
        self.assertEqual(self.p.main.changed, [(0, 2)])
        self.assertEqual(len(self.p.main.probes), 0)
        self.assertEqual(verify(self.data(), W)["extra_overrides"], 1)
        for k in ("chosen", "salt", "values", "short", "hits"):
            d = deepcopy(self.data())
            p = d["probes"][0]
            if k == "chosen":
                p["chosen"] = 0
            if k == "hits":
                d["cost"]["hits"] = 1
            if k == "short":
                p["trials"].pop()
            if k == "salt":
                p["trials"][1]["salt"] = p["trials"][0]["salt"]
            if k == "values":
                p["trials"][0]["values"][0] = 0.5
            with self.assertRaises(ValueError):
                verify(d, W)

    def test_tied_first_and_disjoint_options(self):
        reply = dict(terminal(), stopped="paused")
        self.host.ask.side_effect = [reply, terminal(), terminal()]
        with patch(
            "jepa_wide.encode",
            side_effect=[
                near(0.4),
                dict(near(0.7), stopped="one"),
                dict(near(0.6), stopped="one"),
            ],
        ), patch("jepa_path_player.encode", return_value=near(0.4)):
            self.assertEqual(self.move([1], [2]), 2)
        self.assertEqual(
            [c.args[0] for c in self.host.ask.call_args_list],
            ["path_begin", "paths", "paths"],
        )
        p = self.p.probes[0]
        self.assertEqual(p["primary"]["chosen"], 0)
        self.assertEqual(verify(self.data(), W)["screened"], 1)
        d = deepcopy(self.data())
        d["probes"][0]["primary"]["choices"][1] = 2
        with self.assertRaises(ValueError):
            verify(d, W)
        d = deepcopy(self.data())
        d["probes"][0]["primary"]["trials"][0]["trace"]["x"][1][0][0] = 0.41
        with self.assertRaises(ValueError):
            verify(d, W)

    def test_continued_and_second_sample(self):
        self.host.ask.side_effect = [
            dict(terminal(), stopped="paused"),
            terminal(4),
            terminal(5),
        ]
        self.assertEqual(self.move([1], [2]), 1)
        self.assertEqual(
            [c.args[0] for c in self.host.ask.call_args_list],
            ["path_begin", "path_finish", "paths"],
        )
        self.assertEqual(verify(self.data(), W)["paired"], 2)
        d = self.data()
        cache = reuse(d)
        self.p = Wide(self.search, 0, cache.copy())
        self.host.reset_mock()
        self.assertEqual(self.move([1], [2]), 1)
        self.host.ask.assert_not_called()
        self.assertEqual(verify(self.data(), W, cache)["hits"], 2)
        with self.assertRaises(ValueError):
            verify(self.data(), W, {})
        self.assertFalse(tied(first(d["probes"][0]["trials"][0]["trace"])))

    def test_stale_or_bad_reply(self):
        self.host.ask.return_value = dict(error="no pending path")
        with self.assertRaises(ValueError):
            resume(self.host, 1, dict(terminal(), stopped="paused"))
        with self.assertRaises(ValueError):
            resume(self.host, 1, terminal())
        self.host.ask.return_value = terminal()
        with self.assertRaises(ValueError):
            self.move([1], [])
        self.row["truth"] = []
        with self.assertRaises(ValueError):
            self.move([], [1])

    def test_unavailable_draws_retain_teacher(self):
        self.host.ask.return_value = dict(error="sample changed observation")
        self.assertEqual(self.move([1], []), 0)
        self.assertEqual(self.host.ask.call_count, 4)
        self.assertEqual(verify(self.data(), W)["sample changed observation"], 4)

    def test_no_later_values_for_a_screened_cache(self):
        tr = near(0.4)
        tr["x"] = [line + [[v] * 3] * 4 for line, v in zip(tr["x"], [0.2, 0.9])]
        tr["end"] = [[False] * 5, [False] * 5]
        tr["stopped"] = None
        p = dict(
            index=0,
            observation="o",
            choices=[0, 1],
            chosen=1,
            trials=[dict(salt=44, trace=tr)],
        )
        r = reuse(dict(probes=[p]))
        self.assertEqual(next(iter(r.values())), near(0.4))
        self.assertEqual(len(tr["x"][0]), 5)

    @unittest.skipUnless(
        os.environ.get("JEPA_PATH_NATIVE"), "development archive required"
    )
    def test_recorded_menu_matches(self):
        root = Path(os.environ["JEPA_PATH_NATIVE"])
        d = read(root / "path-duels/static-5/000-0.json.gz")
        w = json.loads((root / "path-fit-38/weights/settings.json").read_text())[
            "models"
        ]["static-5"]
        verify_base(d, "static-5", w)
        cache = reuse(d)
        self.assertTrue(any(t.get("stopped") == "paused" for t in cache.values()))
        for k, trace in cache.items():
            self.assertEqual(len(k), 5)
            if trace.get("stopped") == "paused":
                self.assertTrue(tied(trace))
                self.assertEqual(len(trace["x"][0]), 1)
            self.assertFalse(set(trace) & {"seed", "winner", "truth", "actor"})


if __name__ == "__main__":
    unittest.main()
