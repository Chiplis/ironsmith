"""Checks on the path player, pair audit and optional native fixture."""

from copy import deepcopy
import json
import os
from pathlib import Path
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import numpy as np
import torch
from jepa_path_duels import common_prefix
from jepa_path_player import Pilot, encode, forecast, pick, verify, Search
from jepa_worlds import read

W = dict(adaptive=False, depth=5, weights=np.zeros((5, 3)).tolist())


class Sample:
    def __init__(self):
        self.calls = 0
        self.paused = 0

    def ask(self, cmd, salt, choices, depth, prior):
        assert cmd == "paths" and choices == [0, 1] and depth == 5 and prior == {}
        self.calls += 1
        return dict(
            boundaries=[
                [dict(winner=1, turn=4), dict(winner=0, turn=4)] for _ in range(depth)
            ],
            stopped=None,
        )

    def pause(self):
        self.paused += 1


class Player(unittest.TestCase):
    def test_fewer_than_two_successes(self):
        self.assertIsNone(pick([], [0, 1]))
        self.assertEqual(
            pick([dict(values=[0.2, 0.8])] + [dict(error="no world")] * 3, [3, 0]), 3
        )
        self.assertEqual(
            pick([dict(values=[0.2, 0.8]), dict(values=[0.31, 0.29])], [0, 1]), 0
        )
        self.assertEqual(
            pick([dict(values=[0.2, 0.8]), dict(values=[0.31, 0.32])], [4, 3]), 3
        )
        self.assertEqual(pick([dict(values=[0.2, 0.21])], [3, 5]), 3)

    def test_fallback_and_depth(self):
        x = np.zeros((2, 5, 3))
        x[0] = 0.4
        x[1, :3] = 0.3
        x[1, 3:] = 0.95
        r = dict(x=x.tolist(), end=np.zeros((2, 5), bool).tolist(), stopped=None)
        v = forecast(r, 2, "static-5", W)
        np.testing.assert_allclose(v, [0.4, 0.56])
        np.testing.assert_allclose(forecast(r, 2, "two-3", W), [0.4, 0.3])
        short = dict(
            x=x[:, :3].tolist(),
            end=np.zeros((2, 3), bool).tolist(),
            stopped="rollout work limit",
        )
        np.testing.assert_allclose(forecast(short, 2, "static-5", W), [0.4, 0.3])
        with self.assertRaises(ValueError):
            forecast(dict(short, stopped=None), 2, "static-5", W)

    def test_hidden_input_or_wrong_time(self):
        reply = Sample().ask("paths", 1, [0, 1], 5, {})
        with self.assertRaises(ValueError):
            encode(None, reply, 3, 0, 2)
        reply["boundaries"][0][0]["truth"] = []
        with self.assertRaises(ValueError):
            encode(None, reply, 4, 0, 2)
        reply = Sample().ask("paths", 1, [0, 1], 5, {})
        del reply["boundaries"][1][0]
        with self.assertRaises(ValueError):
            encode(None, reply, 4, 0, 2)

    @patch("jepa_path_player.describe", side_effect=lambda row, k, names: str(k))
    @patch("jepa_path_player.tempo_options", return_value=[1])
    def test_cache_and_score_audit(self, moves, names):
        search = SimpleNamespace(encoder=None, names=[], weights=W)
        host = Sample()
        cache = {}
        records = []
        row = dict(actor=0, x="0401", base=0, ask="May", turn=4)
        for policy in ("static-5", "two-3"):
            p = Pilot(search, 0, policy, cache)
            self.assertEqual(p.decide(host, row, None, 1), 1)
            self.assertEqual(p.decide(host, row, None, 2), 0)
            self.assertEqual(len(p.probes), 1)
            d = dict(
                probes=p.probes, cost=p.cost, changes=p.changed, end=dict(winner=0)
            )
            verify(d, policy, W)
            records.append(d)
        self.assertEqual((host.calls, host.paused), (2, 2))
        self.assertEqual(common_prefix(*records), 2)
        p = Pilot(search, 0, "two-3", cache)
        p.changed = [(0, 1)]
        p.decide(host, row, None, 1)
        self.assertEqual(host.calls, 4)
        for change in ("salt", "chosen", "values", "x"):
            edited = deepcopy(records[-1])
            probe = edited["probes"][0]
            t = probe["trials"][0]
            if change == "salt":
                t["salt"] += 1
            if change == "values":
                t["values"][0] = 0.8
            if change == "chosen":
                probe["chosen"] = 0
            if change == "x":
                t["trace"]["x"][1][2][0] = 0.0
            with self.assertRaises(ValueError):
                verify(edited, "two-3", W)
            if change in ("salt", "x"):
                with self.assertRaises(ValueError):
                    common_prefix(records[0], edited)


@unittest.skipUnless(
    os.environ.get("JEPA_PATH_NATIVE"), "requires native development paths"
)
class Native(unittest.TestCase):
    def test_native_frames(self):
        torch.set_num_threads(1)
        root = Path(os.environ["JEPA_PATH_NATIVE"])
        w = json.loads((root / "path-fit-38/weights/settings.json").read_text())[
            "models"
        ]["static-5"]
        search = Search(root, w)
        files = sorted((root / "paths-native").glob("*-actor-paths.json.gz"))
        self.assertTrue(files)
        for f in files:
            reply = read(f)
            n = len(reply["choices"])
            trace = encode(search.encoder, reply, reply["turn"], reply["seat"], n)
            for policy in ("static-5", "two-3"):
                v = forecast(trace, n, policy, w)
                for i, leaf in enumerate(
                    reply["boundaries"][4 if policy == "static-5" else 2]
                ):
                    if "winner" in leaf:
                        self.assertEqual(
                            v[i],
                            (
                                0.5
                                if leaf["winner"] is None
                                else float(leaf["winner"] == reply["seat"])
                            ),
                        )


if __name__ == "__main__":
    unittest.main()
