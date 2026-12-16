"""Checks for same-sample forecasts at two turn boundaries."""

from collections import Counter
from copy import deepcopy
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock
import json
import os
import random
import unittest


if Path("v125-64.pt").exists():
    import numpy as np
    from jepa_campaign_report import audit, temporal_pair
    from jepa_match import verify as replay
    from jepa_temporal import score, verify
    from jepa_temporal_report import align, summarize
    from jepa_turn import choose
    from jepa_worlds import read


@unittest.skipUnless(Path("v125-64.pt").exists(), "requires prepared Cantrip archive")
class TestTemporal(unittest.TestCase):
    def setUp(self):
        self.p = dict(turn=2, horizon=0, choices=[0, 1], observation="abc", trials=[])
        self.rng = random.Random("turn-v1:abc")
        self.pilot = SimpleNamespace(
            seat=1,
            cost=Counter(),
            policy=SimpleNamespace(rater=Mock(), cfg=dict(value="temporal")),
        )
        self.host = Mock()
        self.host.ask.return_value = [dict(turn=5), dict(turn=5)]
        self.pilot.policy.rater.values.return_value = np.array([0.5, 0.57])
        self.data = dict(probes=[self.p], cost=self.pilot.cost)

    def play(self, values=(0.5, 0.51), done=False):
        t = dict(
            salt=self.rng.getrandbits(56),
            values=list(values),
            turns=[3, 3],
            terminal=[False, done],
        )
        self.p["trials"].append(t)
        return score(self.pilot, self.host, self.p, t)

    def check(self):
        verify(self.data, self.pilot.policy.cfg["value"])

    def test_same_draw_earlier_than_pruning(self):
        a = self.play()
        t = self.p["trials"][0]
        self.host.ask.assert_called_once_with("conditioned", t["salt"], [0, 1], 2, {})
        self.pilot.policy.rater.values.assert_called_once_with(
            self.host.ask.return_value, 1
        )
        self.assertLess(np.ptp(t["temporal"]["near"]), 0.029 / 2)
        self.assertGreater(np.ptp(a), 0.029 / 2)
        np.testing.assert_allclose(a, [0.5, 0.54])
        self.assertEqual(choose([a, self.play()], 0.029), 1)
        self.assertEqual(self.pilot.cost, dict(temporal_paired=2))
        self.check()
        self.data["probes"] = [
            dict(observation="abc", turn=2, screen=self.p, horizon=2, trials=[])
        ]
        self.check()

    def test_far_control(self):
        self.pilot.policy.cfg["value"] = "temporal-far"
        np.testing.assert_allclose(self.play(), [0.5, 0.57])
        self.check()
        with self.assertRaises(ValueError):
            verify(self.data, "temporal")

    def test_exact_outcomes(self):
        np.testing.assert_allclose(self.play((0.5, 1.0), True), [0.5, 1.0])
        np.testing.assert_allclose(self.play((0.3, 0.3)), [0.3, 0.3])
        self.host.ask.assert_not_called()
        self.host.ask.return_value[1].update(turn=4, winner=0)
        self.pilot.policy.rater.values.return_value = np.array([0.37, 0])
        np.testing.assert_allclose(self.play(), [0.37, 0])
        self.check()

    def test_missing_forecasts(self):
        self.p["trials"].append(
            dict(salt=self.rng.getrandbits(56), error="unavailable")
        )
        self.host.ask.return_value = dict(error="unavailable")
        np.testing.assert_allclose(self.play(), [0.5, 0.51])
        self.assertEqual(self.pilot.cost, dict(temporal_unavailable=1))
        self.check()
        self.host.ask.return_value = [dict(turn=5)]
        with self.assertRaises(ValueError):
            self.play()

    def test_bad_evidence(self):
        self.play()
        for key, val in [
            ("salt", 2),
            ("choices", [1, 0]),
            ("far", [0.2, np.nan]),
            ("turns", [4, 5]),
            ("terminal", [True, False]),
        ]:
            data = deepcopy(self.data)
            data["probes"][0]["trials"][0]["temporal"][key] = val
            with self.subTest(key=key), self.assertRaises(ValueError):
                verify(data, "temporal")
        for key, val in [
            ("salt", 2),
            ("values", [0.5, 0.51]),
            ("turns", [4, 3]),
            ("terminal", [True, False]),
        ]:
            data = deepcopy(self.data)
            data["probes"][0]["trials"][0][key] = val
            with self.subTest(key=key), self.assertRaises(ValueError):
                verify(data, "temporal")
        self.pilot.cost.clear()
        with self.assertRaises(ValueError):
            self.check()

    def test_report(self):
        d = dict(
            depth=np.array([1, 1, 3]),
            deal=np.array([1, 2, 2]),
            seat=np.zeros(3),
            turn=np.ones(3),
            y=np.ones((3, 2)),
            group=np.zeros(3),
            fit=np.ones(3),
        )
        np.testing.assert_array_equal(align(d), [[1], [2]])
        for field, v in [
            ("depth", [1, 1, 1]),
            ("depth", [3, 1, 3]),
            ("fit", [0, 0, 1]),
            ("group", [0, 1, 0]),
        ]:
            with self.subTest(field=field), self.assertRaises(ValueError):
                align(dict(d, **{field: np.array(v)}))
        report = summarize(
            np.array([1, -1, 1]),
            np.array([0, 0.06, 0]),
            np.array([0.09, -0.06, 0.1]),
            np.array([2, 2, 2]),
            np.array([1, 1, 2]),
            0.03,
        )
        self.assertEqual(report["matchups"], 1)
        self.assertEqual(report["average_vs_near"]["net95"], [3, 3])

    def test_matched_arms(self):
        a = dict(
            cfg=dict(
                profile="resources",
                condition=True,
                segments=True,
                value="temporal",
                actor_sha256="a",
                position_sha256="p",
                code_sha256={"jepa_temporal.py": "v"},
            )
        )
        b = deepcopy(a)
        b["cfg"]["value"] = "temporal-far"
        temporal_pair([a, b])
        for k, v in [
            ("transformer", "extra"),
            ("value", "other"),
            ("code_sha256", {"jepa_temporal.py": "other"}),
        ]:
            with self.subTest(key=k), self.assertRaises(ValueError):
                temporal_pair([a, dict(cfg=dict(b["cfg"], **{k: v}))])

    @unittest.skipUnless(
        os.getenv("JEPA_TEMPORAL_RUN"), "needs opening development games"
    )
    def test_native(self):
        folder = Path(os.environ["JEPA_TEMPORAL_RUN"])
        cfg = json.loads((folder / "settings.json").read_text())["cfg"]
        game = json.loads((folder.parent / "dev" / "settings.json").read_text())[
            "games"
        ][0]
        seen = 0
        for seat in (0, 1):
            d = read(folder / f"000-{seat}.json.gz")
            audit(d, game, seat)
            verify(d, cfg["value"])
            replay(game, d)
            seen += d["cost"].get("temporal_paired", 0)
        self.assertGreater(seen, 0)
