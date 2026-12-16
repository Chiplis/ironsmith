"""Check the deployable decision rule without consuming any training outcomes."""

import copy
from pathlib import Path
import os, unittest
import numpy as np
from jepa_frontier import load
from jepa_trust import extract, choose, summary, decide, vote


def example():
    return dict(
        x=[[[0.2] * 3, [0.5] * 3], [[0.6] * 3, [0.5] * 3]],
        end=[[False, False], [False, False]],
        stopped="rollout work limit",
    )


class Trust(unittest.TestCase):
    def test_agreement(self):
        self.assertTrue(decide(True, True, -1.0, "resolve"))
        self.assertFalse(decide(True, True, -1.0, "veto"))
        for f, s in [(False, True), (True, False)]:
            for rule in ("resolve", "veto"):
                self.assertTrue(decide(f, s, 0.0001, rule))
                self.assertFalse(decide(f, s, 0.0, rule))
                self.assertFalse(decide(False, False, 100.0, rule))

    def test_missing(self):
        self.assertFalse(vote([0.2], False)[-1])
        self.assertFalse(vote([], False).any())
        self.assertTrue(vote([0.1, -0.01], True)[-1])
        with self.assertRaises(ValueError):
            vote([0.1, -0.011], True)
        with self.assertRaises(ValueError):
            vote([0.03, 0.03], True)
        with self.assertRaises(ValueError):
            vote([np.nan], False)
        with self.assertRaises(ValueError):
            decide(True, True, np.inf, "resolve")

    def test_orientation(self):
        a = example()
        d = summary(a)
        self.assertTrue(np.all(d[:3] > 0))
        a["x"].reverse()
        np.testing.assert_array_equal(d[:9], -summary(a)[:9])
        self.assertEqual(len(d), 23)

    def test_corruption(self):
        for key, val in [
            ("end", [[True, False], [False, False]]),
            ("stopped", None),
            ("x", [[[1, 2, 3]]]),
        ]:
            with self.assertRaises(ValueError):
                summary(dict(example(), **{key: val}))


@unittest.skipUnless(os.environ.get("TRUST_RUN"), "needs archived menu")
class Live(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        root = Path(os.environ["TRUST_RUN"])
        folder = root / "crossed"
        c = load(folder / "deals/settings.json")["cases"][0]
        game = load(root / "card-games-0" / f"{c['file']:04}.json.gz")[c["position"]]
        cls.row = game["rows"][c["queries"][0]["index"]]
        cls.record = load(folder / "base/000.json.gz")["results"][0]["record"]
        cls.answer = load(folder / "extra/000.json.gz")["results"][0]["answer"]
        info = load(Path("texts.json"))
        cls.texts = [""] + [info.get(k, "") for k in load(Path("names.json"))]

    def test_visible_only(self):
        for key in (
            "seed",
            "pair",
            "truth",
            "end",
            "winner",
            "label",
            "outcome",
            "sampled_opponent",
        ):
            with self.assertRaises(ValueError):
                extract(
                    dict(self.row, **{key: 0}), self.texts, self.record, self.answer
                )
        with self.assertRaises(ValueError):
            extract(
                self.row,
                self.texts,
                dict(self.record, observation="wrong"),
                self.answer,
            )

    def test_one_draw(self):
        t = extract(self.row, self.texts, self.record, self.answer)
        self.assertFalse(t["five"] or t["stop"])
        self.assertEqual(
            len(t["x"]["full"]),
            sum(len(t["x"][k]) for k in ("menu", "votes", "trajectory")),
        )
        self.assertEqual(
            choose(
                self.row,
                self.texts,
                self.record,
                self.answer,
                [42] + [0] * len(t["x"]["full"]),
            ),
            self.row["base"],
        )

    def test_different_world(self):
        answer = copy.deepcopy(self.answer)
        next(v for v in answer["events"] if "votes" in v)["salt"] += 1
        with self.assertRaises(ValueError):
            extract(self.row, self.texts, self.record, answer)

    def test_no_path(self):
        rec = dict(
            self.record,
            samples=[],
            arms={"static-5": dict(status="unavailable", gaps=[])},
        )
        ans = dict(events=[], methods=dict(both="unavailable"))
        self.assertEqual(choose(self.row, self.texts, rec, ans, None), self.row["base"])

    def test_noise(self):
        rec = copy.deepcopy(self.record)
        answer = copy.deepcopy(self.answer)
        first = extract(self.row, self.texts, rec, answer)
        for event in rec["samples"]:
            event["salt"] += 3
        for event in answer["events"]:
            event["salt"] += 3
        rec["noise"] = 1
        answer["noise"] = 1
        np.testing.assert_array_equal(
            first["x"]["full"], extract(self.row, self.texts, rec, answer)["x"]["full"]
        )
