"""Runtime and replay checks for nine-turn sampled search."""

import json, os
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch
import unittest
import numpy as np
import torch
from jepa_extension_player import sample, rate, Selective, audit_trace, common, POLICY
from jepa_extension import evaluate
from test_jepa_extension import fixture
from jepa_path_player import Search
from jepa_worlds import read


class MockHost:
    def __init__(self, layers, stop=None):
        self.layers = layers
        self.stop = stop
        self.at = 0

    def ask(self, cmd, *args):
        if cmd == "path_begin":
            self.at = 0
        n = {"path_begin": 1, "path_until": 3, "path_finish": 9}[cmd]
        end = min(len(self.layers), n)
        reply = dict(
            boundaries=self.layers[self.at : end],
            stopped=self.stop if end < n else ("paused" if n < 9 else None),
            work=[end] * len(self.layers[0]),
        )
        self.at = end
        return reply


class LiveTests(unittest.TestCase):
    def test_truncation(self):
        x, t, p = fixture()
        trace = dict(
            x=x[2, :, :5].tolist(),
            end=t[2, :, :5].tolist(),
            stopped="rollout work limit",
            work=[[1] * 3, [8] * 3, [161, 25, 27]],
        )
        s = rate(trace, 3, POLICY, p)
        self.assertTrue(np.allclose(s, [0.4, 0.4, 0.5]))
        with self.assertRaises(ValueError):
            rate(dict(trace, stopped=None), 3, POLICY, p)
        with self.assertRaises(ValueError):
            rate(dict(trace, work=[[1] * 3, [0] * 3, [161] * 3]), 3, POLICY, p)
        with self.assertRaises(ValueError):
            rate(dict(trace, work=[[1] * 3, [8] * 3]), 3, POLICY, p)

    def test_selective(self):
        x, t, p = fixture()
        h, s = evaluate(x, t, p)
        for i in range(4):

            def build(_, reply, *args, **kwargs):
                j = len(reply["boundaries"])
                return dict(
                    x=x[i, :, :j].tolist(),
                    end=t[i, :, :j].tolist(),
                    stopped=reply["stopped"],
                )

            host = MockHost([[0, 1, 2]] * 9)
            with patch("jepa_extension_player.encode", side_effect=build):
                trace = sample(host, None, 0, 4, [0, 1, 2], 23, p)
            self.assertEqual(host.at, h[i])
            self.assertTrue(np.allclose(rate(trace, 3, POLICY, p), s[i]))

    def test_terminal(self):
        plan = fixture()[2]
        h = MockHost([[dict(turn=4, winner=1), dict(turn=4, winner=0)]] * 9)
        player = Selective(SimpleNamespace(encoder=None, names=[], weights=plan), 0)
        row = dict(x="0001", actor=0, base=0, ask="May", turn=4)
        with patch("jepa_path_player.tempo_options", return_value=[1]), patch(
            "jepa_path_player.describe", side_effect=lambda r, i, n: str(i)
        ):
            choice = player.decide(h, row, None, 1)
        self.assertEqual(choice, 1)
        info = dict(probes=player.probes, cost=player.cost)
        self.assertEqual(audit_trace(info, plan)["requested_3"], 2)
        player.probes[0]["trials"][0]["values"][0] = 0.8
        with self.assertRaises(ValueError):
            audit_trace(info, plan)

    def test_different_paths(self):
        a = dict(
            probes=[
                dict(
                    index=0,
                    turn=1,
                    ask="May",
                    observation="b",
                    choices=[0, 1],
                    names=["n", "y"],
                    chosen=1,
                    trials=[dict(salt=1, error="size")],
                )
            ],
            end=dict(winner=0),
            changes=[],
        )
        self.assertEqual(common(a, a), 0)
        with self.assertRaises(ValueError):
            common(dict(a, end=dict(winner=1)), a)


@unittest.skipUnless(os.getenv("JEPA_EXTEND"), "needs nine-turn actor fixtures")
class FrozenFixtures(unittest.TestCase):
    def test_reuse(self):
        torch.set_num_threads(1)
        root = Path(os.environ["JEPA_EXTEND"])
        plan = json.loads((root / "extension/weights/settings.json").read_text())[
            "model"
        ]
        search = Search(root, plan)
        for rec in json.loads((root / "extension-native/result.json").read_text())[
            "checks"
        ]:
            d = read(root / "extension-native" / rec["file"])
            case = read(
                root
                / "paths-native"
                / rec["file"].replace(".json.gz", "-actor-history.json.gz")
            )
            host = MockHost(d["layers"])
            tr = sample(
                host,
                search.encoder,
                case["seat"],
                case["turn"],
                case["choices"],
                case["salt"],
                plan,
            )
            values = rate(tr, len(case["choices"]), POLICY, plan)
            self.assertTrue(np.isfinite(values).all())


if __name__ == "__main__":
    unittest.main()
