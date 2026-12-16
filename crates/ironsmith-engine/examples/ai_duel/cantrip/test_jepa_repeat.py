"""Exercise missing draws, common prefixes and independent stopping decisions."""

import unittest
import os
from pathlib import Path
import numpy as np

from jepa_repeat import decide, verify, combine, infer, SELECTIVE, FIVE
from jepa_path_player import sample_rng
from jepa_stopping import pools
from jepa_resample_run import audit
from jepa_repeat_panel import summarize
from jepa_frontier import load, digest
from test_jepa_stopping import fixture, rule
from test_jepa_extension import fixture as base, model


def policy(h):
    d, m = fixture()
    return dict(
        rule=rule(d, m, h),
        evaluator=pools(model(3), model(5), model(9)),
        threshold=0.08,
        controller=base()[2],
    )


def trace(gain, n=9):
    x = np.full((2, n, 3), 0.4)
    x[1] += gain
    return dict(
        x=x.tolist(),
        end=np.zeros((2, n), bool).tolist(),
        stopped=None,
        work=[[1, 1], [22, 27]],
    )


def source(*trials):
    rng = sample_rng("public")
    return dict(
        observation="public",
        samples=[
            dict(
                salt=rng.getrandbits(56),
                **(v if "error" in v else dict(traces={SELECTIVE: v}))
            )
            for v in trials
        ],
    )


def missing(*args):
    raise AssertionError("cache miss")


class RepeatTest(unittest.TestCase):
    def test_keep_after_one(self):
        d = source(trace(0.01, 1), trace(0.8))
        w = policy(1)
        r = decide(d, w, missing)
        self.assertEqual(len(r["events"]), 1)
        self.assertEqual(r["methods"]["both"], "weak")
        verify(d, w, r)

    def test_extend_and_verify(self):
        d = source(trace(0.07, 1))
        w = policy(7)
        r = decide(d, w, lambda salt: trace(0.07))
        self.assertEqual(len(r["extra"]), 2)
        self.assertEqual(
            r["methods"], dict(both="change", selective="change", threshold="weak")
        )
        verify(d, w, r)
        r["extra"][0]["trace"]["x"][0][0][0] = 0.3
        with self.assertRaises(ValueError):
            verify(d, w, r)

    def test_disagree(self):
        d = source(trace(0.45), trace(-0.03))
        w = policy(2)
        r = decide(d, w, missing)
        self.assertEqual(r["methods"]["both"], "decline")
        self.assertEqual(r["methods"]["selective"], "decline")
        r["methods"]["both"] = "change"
        with self.assertRaises(ValueError):
            verify(d, w, r)

    def test_rejected_samples(self):
        failures = [dict(error="prefix invalidated") for _ in range(4)]
        w = policy(1)
        for rows, status in [
            (failures, "unavailable"),
            ([trace(0.2)] + failures[:3], "insufficient"),
        ]:
            d = source(*rows)
            r = decide(d, w, missing)
            self.assertEqual(r["methods"]["both"], status)
            verify(d, w, r)
            d["samples"][0]["salt"] += 1
            with self.assertRaises(ValueError):
                verify(d, w, r)

    def test_truncated(self):
        short = trace(0.15, 4)
        w = policy(7)
        self.assertIsNone(infer(short, w, "forecast"))
        short["stopped"] = "rollout work limit"
        b = infer(short, w, "forecast")
        self.assertTrue(b["truncated"])
        self.assertEqual([b["used"], b["requested"]], [4, 5])
        with self.assertRaises(ValueError):
            combine(short, trace(0.15, 5))

    def test_report(self):
        ref = dict(
            y=np.array([1, 0, -1]),
            group=np.array([2, 2, 4]),
            deal=np.array([0, 1, 2]),
            seat=np.array([0, 1, 1]),
            turn=np.array([1, 2, 3]),
        )
        d = {}
        for i in [0, 2]:
            q = dict(primary=True, broad=True, seat=ref["seat"][i], turn=ref["turn"][i])
            arms = {SELECTIVE: dict(advance=True, status="change")}
            ans = dict(
                methods=dict(
                    both="change" if i == 0 else "weak",
                    threshold="unavailable",
                    selective="decline",
                )
            )
            d[i] = q, dict(arms=arms), ans
        report = summarize(d, ref)
        self.assertEqual(report["methods"]["both"]["vs_switch"]["net"], 1)
        del d[2]
        with self.assertRaises(ValueError):
            summarize(d, ref)

    @unittest.skipUnless(os.getenv("JEPA_REPEAT"), "archived native draws")
    def test_real_draw(self):
        a = Path(os.environ["JEPA_REPEAT"])
        cases = load(a / "resample-panel/deals/settings.json")["cases"]
        old = load(a / "resample/000.json.gz")
        plan = dict(
            controller=load(a / "extension/weights/settings.json")["model"],
            screen=load(a / "triage/weights/settings.json")["rules"]["switch"],
            fixed=load(a / "path-fit-38/weights/settings.json")["models"][FIVE],
        )
        audit(cases[0], old, digest(a / "resample/settings.json"), plan)
        rec = old["results"][0]["record"]
        d = rec["samples"][0]["traces"]
        w = policy(1)
        w["controller"] = plan["controller"]
        value = infer(combine(d[SELECTIVE], d[FIVE]), w, "selective")
        self.assertAlmostEqual(value["gap"], rec["arms"][SELECTIVE]["gaps"][0])


if __name__ == "__main__":
    unittest.main()
