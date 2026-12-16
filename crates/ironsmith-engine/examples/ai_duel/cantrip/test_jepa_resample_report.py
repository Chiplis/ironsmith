"""Check outcome joins and reject evidence from the wrong action or deal."""

import unittest
from pathlib import Path
import os
import numpy as np
from jepa_resample_report import status, measure, FIVE, SELECTIVE, METHODS
from jepa_frontier import load
from jepa_resample_run import audit, register


def example():
    y = np.array([1, -1, 1, 1, -1, 0, 0])
    d = dict(
        y=y,
        group=np.array([1, 1, 1, 2, 2, 3, 4]),
        deal=np.array([1, 1, 1, 4, 5, 6, 7]),
        seat=np.zeros(len(y)),
        turn=np.arange(len(y)),
    )
    for k in METHODS:
        d[k + "_kept"] = y != 0
    rows = {}
    for i, s in enumerate(
        ["change", "change", "change", "unavailable", "insufficient"]
    ):
        rows[i] = dict(
            deal=int(d["deal"][i]),
            seat=0,
            turn=i,
            primary=i != 2,
            broad=True,
            arms={
                SELECTIVE: dict(status=s, advance=i not in (1, 3)),
                FIVE: dict(status="decline"),
            },
        )
    return rows, d


class ReportTest(unittest.TestCase):
    def test_distinct_and_unsupported(self):
        rows, d = example()
        r = measure(rows, d)
        self.assertEqual((r["unchanged"], r["groups"], r["deals"]), (2, 4, 5))
        a = r["methods"]["switch"]
        self.assertEqual(
            [a[k] for k in ["net", "rescued_deals", "rescues", "harms"]], [2, 1, 2, 0]
        )
        self.assertEqual(a["possible_harm"], {"screened": 1, "insufficient": 1})
        self.assertEqual(a["possible_rescue"], {"change": 2, "unavailable": 1})
        self.assertEqual(r["methods"]["selective-main"]["net"], 0)
        self.assertEqual(r["methods"]["selective-all"]["net"], 1)
        self.assertEqual(r["contrasts"]["switch_minus_selective-main"]["net"], 2)

    def test_missing_or_misplaced(self):
        rows, d = example()
        rows[0]["turn"] = 8
        with self.assertRaises(ValueError):
            measure(rows, d)
        del rows[0]
        with self.assertRaises(ValueError):
            measure(rows, d)

    @unittest.skipUnless(os.getenv("RESAMPLE"), "needs the archived check")
    def test_archived_menus_and_direct_draw(self):
        a = Path(os.environ["RESAMPLE"])
        cases, weights = register(a)
        data = {}
        with np.load(a / "triage/predictions.npz", allow_pickle=False) as pred:
            d = dict(pred)
        for case in cases:
            for q in case["queries"]:
                i = q["id"]
                arms = {
                    FIVE: dict(status="change" if d["five"][i] >= 0.032 else "weak"),
                    SELECTIVE: dict(
                        status="change" if d["selective"][i] >= 0.032 else "weak",
                        advance=bool(d["switch_extend"][i]),
                    ),
                }
                data[i] = dict(q, arms=arms, deal=case["seed"])
        r = measure(data, d)
        self.assertEqual((r["deals"], r["groups"], r["unchanged"]), (406, 110, 2187))
        ref = load(a / "triage/result.json")["methods"]
        for k, t in r["methods"].items():
            for f in ("net", "rescues", "harms", "rescued_deals", "harmed_deals"):
                self.assertEqual(t[f], ref[k][f])
            self.assertEqual(t["vs_recorded"]["net"], 0)
            self.assertEqual(t["vs_shortlist"]["net"], ref[k]["vs_selective"]["net"])
        first = load(a / "resample/000.json.gz")
        audit(cases[0], first, first["plan"], weights)
        self.assertEqual(first["repeat"]["depths"], {SELECTIVE: 9, FIVE: 5})
        first["results"][0]["record"]["arms"][FIVE]["status"] = "wrong"
        with self.assertRaises(ValueError):
            audit(cases[0], first, first["plan"], weights)


if __name__ == "__main__":
    unittest.main()
