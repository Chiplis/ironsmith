"""Policy rollouts, replay integrity and prospectively held comparison groups."""

from copy import deepcopy
import os
from pathlib import Path
import unittest
from unittest.mock import patch

if Path("v125-64.pt").exists():
    import numpy as np
    from jepa_campaign_report import audit, policy_pair
    from jepa_intent import better, policy, extend, verify, Replay
    from jepa_worlds import read
    from jepa_scale import held_jobs, report


@unittest.skipUnless(Path("v125-64.pt").exists(), "requires prepared Cantrip archive")
class PolicyTests(unittest.TestCase):
    @unittest.skipUnless(os.getenv("JEPA_INTENT_RUN"), "requires development games")
    def test_historical_control_must_match_shared_settings(self):
        import json

        path = Path(os.environ["JEPA_INTENT_RUN"])
        inputs = [
            json.loads((f / "settings.json").read_text())
            for f in (path, path.parent / "beam-base")
        ]
        policy_pair(deepcopy(inputs))
        for key, changed in (
            ("actor_sha256", "other"),
            ("budget", 0),
            ("develop", True),
            ("margin", 0.012),
            ("value", "mix"),
        ):
            bad = deepcopy(inputs)
            bad[1]["cfg"][key] = changed
            with self.assertRaises(ValueError):
                policy_pair(bad)

    def test_two_draws_required_and_one_good_draw_cannot_hide_reversal(self):
        a = dict(values=[0.43, 0.54])
        b = dict(values=[0.65, 0.62])
        self.assertFalse(better([a, b]))
        self.assertFalse(better([a, {"error": "invalidated"}]))
        self.assertTrue(
            better([a, {"error": "invalidated"}, dict(values=[0.27, 0.27])])
        )
        self.assertFalse(better([dict(values=[0.2, 0.21])] * 2))

    def test_only_the_first_deviation_uses_this_prefix(self):
        a = dict(actor=1, turn=5, base=0, ask="Priority", x="00")
        b = dict(a, base=1)
        with patch("jepa_intent.policy", side_effect=[None, ("save", 0)]) as choose:
            self.assertEqual(extend([a, b, a], [3], 1, 5), [3, 0, 0])
            self.assertEqual(choose.call_count, 2)
        with patch("jepa_intent.policy", return_value=None):
            with self.assertRaisesRegex(ValueError, "changed sampled prefix"):
                extend([a, b], [3, 1], 1, 5)
            with self.assertRaisesRegex(ValueError, "wrong visible turn"):
                extend([dict(a, actor=0)], [1], 1, 5)
            with self.assertRaisesRegex(ValueError, "truncated"):
                extend([a], [1, 0, 1], 1, 5)

    def test_reject_privileged_inputs(self):
        for key in ("seed", "end", "winner", "truth", "sampled_opponent"):
            with self.assertRaisesRegex(ValueError, "privileged"):
                policy({key: 1})

    @unittest.skipUnless(os.getenv("JEPA_INTENT_RUN"), "requires development games")
    def test_replay_and_tampering(self):
        data = read(Path(os.environ["JEPA_INTENT_RUN"]) / "000-0.json.gz")
        audit(deepcopy(data), data["matchup"], 0)
        p = next(p for p in data["probes"] if p.get("intent", {}).get("edits"))
        q = next(p for p in data["probes"] if "intent_from" in p)
        self.assertEqual(q["intent_from"], p["index"])
        for field in ("salt", "pick", "step", "missing", "path", "observation", "seat"):
            bad = deepcopy(data)
            root = next(v for v in bad["probes"] if v["index"] == p["index"])
            t = next(v for v in root["trials"] if "values" in v)
            if field == "salt":
                t["salt"] += 1
            elif field == "pick":
                root["chosen"] = root["choices"][0]
            elif field == "step":
                root["intent"]["live"][0]["index"] = root["index"]
            elif field == "missing":
                bad["probes"].remove(q)
            elif field == "path":
                t["path"][0] = root["choices"][0]
            elif field == "observation":
                root["observation"] = "0" * 64
            else:
                root["intent"]["root"]["actor"] = 1
            with self.assertRaises(ValueError, msg=field):
                verify(bad, 0)
        replay = Replay(data)
        replay.check(p["index"], p["intent"]["root"], p["chosen"])
        with self.assertRaisesRegex(ValueError, "unreached policy"):
            replay.finish()


@unittest.skipUnless(Path("v125-64.pt").exists(), "requires prepared Cantrip archive")
class HeldComparisonTests(unittest.TestCase):
    def test_overlap_guard_including_reversed_matchups(self):
        plan = [dict(pair=[i, 500 + i], seeds=[i]) for i in range(392)]
        bulk = [dict(pair=[i, 500 + i], seeds=[1000 + i]) for i in range(200)]
        self.assertEqual(len(held_jobs(plan, bulk)), 88)
        plan[375]["pair"] = [502, 2]
        with self.assertRaises(ValueError):
            held_jobs(plan, bulk)
        plan[375]["pair"] = [375, 875]
        bulk[12]["seeds"] = [375]
        with self.assertRaises(ValueError):
            held_jobs(plan, bulk)

    def test_resampling_keeps_multiple_positions_from_each_matchup_together(self):
        rows = [
            [0, 1, 1, 0.2, -0.1],
            [0, 1, 1, 0.1, 0.5],
            [0, 2, -1, -0.2, 0.1],
            [1, 3, 0, 0, 0.1],
        ]
        stats = report(rows)
        self.assertEqual(stats["jepa"]["rescues"], 2)
        self.assertEqual(stats["jepa"]["distinct_rescue_deals"], 1)
        self.assertEqual(stats["control"]["harms"], 1)
        self.assertEqual(stats["matchups"], 2)
        self.assertEqual(stats["deals"], 3)
        self.assertEqual(stats["net_per_pair"]["difference"], 0.5)
        np.testing.assert_allclose(stats["net_per_pair"]["interval95"], [0, 2 / 3])
        with self.assertRaises(ValueError):
            report([[0, 1, 1, np.nan, 0.2]])


if __name__ == "__main__":
    unittest.main()
