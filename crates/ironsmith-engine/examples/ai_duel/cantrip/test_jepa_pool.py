import unittest
from copy import deepcopy
from jepa_pool import ballots, resolve, select, search
from jepa_resample import FIVE
from jepa_path_player import sample_rng
from jepa_pool_replay import selected, compare


def record(*values):
    rng = sample_rng("visible")
    trials = []
    for gap in values:
        event = dict(salt=rng.getrandbits(56))
        if gap is None:
            event["error"] = "prefix invalidated"
        else:
            event["traces"] = {FIVE: dict(work=[[5, 6]])}
        trials.append(event)
    gaps = [x for x in values if x is not None]
    ok = len(gaps) == 2 and min(gaps) >= -0.01 and sum(gaps) >= 0.064
    return dict(
        choices=[7, 2],
        observation="visible",
        samples=trials,
        arms={
            FIVE: dict(
                attempts=len(values), gaps=gaps, status="change" if ok else "weak"
            )
        },
    )


class PriorPool(unittest.TestCase):
    def test_one_shared_draw_is_one(self):
        a = record(0.002)
        c = resolve(a, a)
        self.assertEqual(len(c["paired"]), 1)
        self.assertEqual(select(a, a), 7)

    def test_shared_unequal(self):
        a = record(0.04, 0.05)
        b = record(-0.27)
        self.assertEqual(select(a, b), 7)
        self.assertTrue(resolve(a, b)["accept"]["either"])
        self.assertFalse(resolve(a, b)["accept"]["pooled"])
        self.assertEqual(select(a, record(0.01)), 2)

    def test_incomplete_votes_cannot_confirm_one_another(self):
        a = record(0.12, None, None, None)
        b = record(None, 0.12, None, None)
        c = resolve(a, b)
        self.assertEqual(len(c["paired"]), 2)
        self.assertFalse(c["accept"]["pooled"])

    def test_asymmetric_rejections(self):
        a = record(None, 0.12, 0.16)
        b = record(0.07, None, 0.04)
        c = resolve(a, b)
        self.assertEqual(c["uniform_work"], 22)
        self.assertEqual(len(c["paired"]), 3)
        self.assertEqual(sorted(c["paired"].values()), [0.07, 0.1, 0.12])
        self.assertEqual(select(a, b), 2)
        self.assertEqual(select(b, a), 2)

    def test_fallback(self):
        a = record(0.032, 0.032)
        self.assertEqual(select(a, a), 2)
        self.assertEqual(select(a, record(None, None, None, None)), 2)
        self.assertEqual(select(record(None, None, None, None), record(0.001)), 7)

    def test_floor(self):
        self.assertEqual(select(record(0.11, -0.01), record(0.12, -0.01)), 2)
        self.assertEqual(select(record(0.11, -0.01), record(0.12, -0.011)), 7)

    def test_wrong_source_or_prompt(self):
        a = record(0.2, 0.3)
        for k, v in [("choices", [2, 7]), ("observation", "other")]:
            b = dict(a)
            b[k] = v
            with self.assertRaises(ValueError):
                resolve(a, b)

    def test_invalid_evidence(self):
        a = record(0.05, 0.06)
        b = deepcopy(a)
        b["samples"][0]["salt"] += 1
        with self.assertRaises(ValueError):
            ballots(b)
        b = deepcopy(a)
        b["arms"][FIVE]["status"] = "weak"
        with self.assertRaises(ValueError):
            ballots(b)
        with self.assertRaises(ValueError):
            ballots(record(float("nan")))
        with self.assertRaises(ValueError):
            ballots(record(1.2))

    def test_native_changed(self):
        a = record(0.21, 0.3)
        b = deepcopy(a)
        b["samples"][0]["traces"][FIVE]["work"] = [[0, 0]]
        with self.assertRaises(ValueError):
            compare(a, b)

    def test_deterministic_live_examples(self):
        cases = [{"queries": [dict(broad=False)]}] + [
            {"queries": [dict(broad=True, id=i), dict(broad=True, id=i + 10)]}
            for i in range(5)
        ]
        self.assertEqual(
            [(i, q["id"]) for i, q in selected(cases)], [(1, 0), (2, 1), (3, 2)]
        )
