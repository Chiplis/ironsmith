"""Checks for adaptive acquisition, reference matching, and unbiased support."""

import os
from pathlib import Path
import unittest
import numpy as np

READY = Path("v125-64.pt").exists()
if READY:
    from jepa_active import (
        probabilities,
        select,
        mixture,
        Native,
        candidates,
        schedule,
        validate,
    )
    from jepa_impact import public, Impact, fit


@unittest.skipUnless(READY, "requires prepared Cantrip archive")
class ActiveTests(unittest.TestCase):
    def test_quota_and_exploration_support(self):
        w = mixture([1.0, 1.0, 2.0, 2.0], [True, True, False, False])
        np.testing.assert_allclose(w, [0.35, 0.35, 0.15, 0.15])
        p = probabilities([10000, 1, 2, 3], 3)
        self.assertEqual(p[0], 1.0)
        self.assertAlmostEqual(p.sum(), 3.0)
        self.assertGreater(p.min(), 0)
        counts = np.zeros(4)
        rng = np.random.default_rng(43)
        for _ in range(4000):
            ids = select(rng, p)
            self.assertEqual(len(set(ids)), 3)
            counts[ids] += 1
        np.testing.assert_allclose(counts / 4000, p, atol=0.024)

    def test_no_winner_or_seeds_in_predictor_inputs(self):
        r = dict(actor=0, turn=1, base=1, x="040000000200")
        for key in ["truth", "end", "winner", "seed"]:
            with self.assertRaises(ValueError):
                public(dict(r, **{key: 1}), 0, ("cast", "pass"))
        self.assertEqual(public(r, 0, ("cast", "pass"))[-1], ("cast", "pass"))

    def test_fresh_samples(self):
        from jepa_active_verify import classify

        helped = dict(pair=[dict(winner=1), dict(winner=0)])
        tied = dict(pair=[dict(winner=None), dict(winner=1)])
        rows = [helped, helped, dict(error="unavailable")]
        self.assertEqual(classify(rows, 0)[0], "insufficient")
        self.assertEqual(classify([*rows, tied], 0)[0], "supported")
        self.assertEqual(classify([*rows, tied], 1)[0], "reversed")
        self.assertEqual(classify([helped, tied, tied], 0)[0], "inconclusive")

    @unittest.skipUnless(
        os.environ.get("JEPA_BULK") and os.environ.get("JEPA_TRAIN_PAIRS"),
        "requires archived trajectories",
    )
    def test_bulk_teacher_identical(self):
        from jepa_bulk import play, jobs
        from jepa_worlds import read

        expected = read(Path(os.environ["JEPA_TRAIN_PAIRS"]) / "0000.json.gz")
        job = jobs(0)[0]
        job["seeds"] = job["seeds"][:2]
        actual = play(os.environ["JEPA_BULK"], job)
        for g, h in zip(expected[:2], actual, strict=True):
            self.assertEqual(g["end"], h["end"])
            if "winner" in g["end"]:
                self.assertEqual(g["turns"], h["turns"])
                self.assertEqual(g["rows"], h["rows"])
        self.assertTrue(any("winner" in g["end"] for g in actual))

    @unittest.skipUnless(
        os.environ.get("JEPA_BULK") and os.environ.get("JEPA_STAGES"),
        "requires both versions of the collector",
    )
    def test_compact_stages(self):
        from jepa_active_verify import Host, MODE, check_root

        job = schedule(0, 1)[0]

        def fetch(actor):
            h = Native(actor, job)
            try:
                return h.start(job["seed"])
            finally:
                h.close()

        g, x = fetch(os.environ["JEPA_STAGES"])
        self.assertEqual((g, x), fetch(os.environ["JEPA_BULK"]))
        h = Host(
            "train.json", job["pair"], "115", MODE, actor=os.environ["JEPA_STAGES"]
        )
        try:
            ref = g["roots"][-1]
            replay = h.ask("seek", job["seed"], 2, ref["index"])
            check_root(dict(ref, x=x[ref["x"]].hex()), replay)
        finally:
            h.close()

    def test_reject_bad_probabilities(self):
        record = dict(
            uniform=True,
            end=dict(winner=0),
            seed=19,
            candidates=1,
            stages=[dict(depth=152, ids=[7], picked=[7], p=[1.0])],
            trials=[dict(id=7, prob=1.0, at=152, end=dict(winner=0))],
        )
        validate(record)
        record["trials"][0]["prob"] = 0.4
        with self.assertRaises(ValueError):
            validate(record)
        record["trials"][0]["prob"] = 1
        record["stages"][0]["picked"] = [8]
        with self.assertRaises(ValueError):
            validate(record)

    def test_impact_distribution_and_priority(self):
        rng = np.random.default_rng(6)
        x = rng.normal(size=(128, 6))
        y = np.arange(128) % 3
        state = fit(x, y, np.ones(128), np.ones(128))
        pred = Impact(state).predict(x)
        np.testing.assert_allclose(pred[:, :3].sum(1), 1, rtol=1e-6)
        np.testing.assert_allclose(
            pred[:, 5],
            (pred[:, 0] + 0.5 * pred[:, 1] + 0.5 * pred[:, 3]) / pred[:, 4],
            rtol=1e-6,
        )

    def test_learned_shortlist(self):
        from jepa_acquisition import family_rates, shortlist, priority
        from jepa_impact import FAMILIES

        x = np.zeros((40, 3 + 2 * len(FAMILIES)))
        x[:20, 3] = 1
        x[20:, 4] = 1
        x[:, 3 + len(FAMILIES) + 2] = 1
        prior = family_rates(x, np.r_[np.zeros(20), np.full(20, 2)], np.ones(40))
        rows = {
            i: dict(
                row=dict(index=i, actor=0),
                actions=(first, "activate"),
                impact=[0.6, 0.1, 0.3, 0.2, 4, 0.1],
            )
            for i, first in enumerate(("cast", "land", "pass"))
        }
        shortlist(rows, prior)
        self.assertGreater(rows[0]["priority"], rows[2]["priority"])
        self.assertGreater(rows[2]["priority"], rows[1]["priority"])
        self.assertGreater(priority(rows[0], prior, 1), priority(rows[0], prior, 0))

    def test_propensity_weighting_by_deal(self):
        from jepa_active import deal_weights

        w = deal_weights([[0.00001, 0.01, 0.01], [0.25, 0.5]])
        self.assertAlmostEqual(w[:3].sum(), w[3:].sum())
        self.assertAlmostEqual(w[3] / w[4], 2.0)
        self.assertAlmostEqual(w.sum(), w.sum() ** 2 / (w @ w))
        with self.assertRaises(ValueError):
            deal_weights([[0.0]])

    def test_loser_control(self):
        from jepa_active import collect_game
        from jepa_loser import check

        # A scoring-free collector must request exactly one terminal batch.
        class Replay:
            def start(self, seed):
                roots = [
                    dict(
                        x=i,
                        actor=i // 10,
                        turn=2,
                        index=i,
                        base=0,
                        options=[[i, 1, "cast", "land"]],
                    )
                    for i in range(20)
                ]
                return dict(
                    seed=seed, pair=[1, 2], roots=roots, turns=[], end=dict(winner=1)
                ), [bytes([i]) for i in range(20)]

            def query(self, depth, ids):
                self.query_args = (depth, len(ids))
                return [(i, dict(winner=0, turn=3), None) for i in ids]

        h = Replay()
        r, _ = collect_game(h, 13, None, None, False, loser=True)
        r.update(uniform=False)
        check(r, dict(pair=[1, 2], seed=13))
        self.assertEqual(h.query_args, (152, 5))
        np.testing.assert_allclose(r["stages"][0]["p"], [0.35] * 10 + [0.15] * 10)
        r["stages"][0]["p"].reverse()
        with self.assertRaises(ValueError):
            validate(r)

    def test_combined_cost_and_paired_deals(self):
        from collections import Counter
        from jepa_supported import evaluate, bootstrap, ARMS

        rows = [
            evaluate(
                Counter(games=1, cpu=300, complete=5, rescues=2),
                [
                    dict(cpu=150, category="supported", counts={}, samples=[])
                    for _ in range(2)
                ],
            ),
            evaluate(Counter(games=1, cpu=300, complete=5, rescues=0), []),
        ]
        result = bootstrap({arm: rows for arm in ARMS})
        self.assertEqual(result["active"]["supported_per_cpu_hour"], 8)
        self.assertEqual(result["uniform"]["supported_deals_per_cpu_hour"], 4)
        self.assertEqual(
            result["contrasts"]["active_minus_loser"]["supported_per_cpu_hour"][
                "interval95"
            ],
            [0.0, 0.0],
        )

    @unittest.skipUnless(os.environ.get("JEPA_BULK"), "requires new acquisition actor")
    def test_next_acquisition(self):
        from jepa_active import collect_game
        from jepa_card_player import CardPlayer
        from jepa_acquisition import BUDGET
        import torch

        torch.set_num_threads(1)
        actor = Path(os.environ["JEPA_BULK"])
        head = Impact(
            torch.load(
                actor.parent / "impact-1" / "impact.pt",
                weights_only=True,
                map_location="cpu",
            )
        )
        head.families = dict(mean=0.07, rates={})
        net = CardPlayer(None, actor.parent / "cards-medium-8" / "model.pt").net
        job = schedule(0, 1)[0]
        h = Native(actor, job)
        try:
            record, blobs = collect_game(h, job["seed"], net, head, False)
        finally:
            h.close()
        record["uniform"] = False
        validate(record)
        self.assertEqual(
            [len(s["picked"]) for s in record["stages"]][:2],
            [BUDGET[0][1], BUDGET[1][1]],
        )
        self.assertTrue(
            any("leaf" in v for r in record["trials"] for v in r.get("views", []))
        )
        record["stages"][1]["ids"].pop()
        with self.assertRaises(ValueError):
            validate(record)

    @unittest.skipUnless(os.environ.get("JEPA_STAGES"), "requires native stage actor")
    def test_stages_match_uninterrupted(self):
        job = schedule(0, 1)[0]

        def run(stages):
            h = Native(os.environ["JEPA_STAGES"], job)
            try:
                g, x = h.start(job["seed"])
                rows = candidates(g, x)
                self.assertGreaterEqual(len(rows), 3)
                ids = list(rows)[:3]
                ends = {}
                for t in stages:
                    out = h.query(t, ids)
                    ids = [i for i, d, b in out if b is not None]
                    ends.update({i: d for i, d, b in out if b is None})
                    for i, d, b in out:
                        if b is not None:
                            self.assertEqual(rows[i]["row"]["turn"] + t, d["turn"])
                    if not ids:
                        break
                self.assertEqual(len(ends), 3)
                self.assertTrue(all("winner" in r for r in ends.values()))
                return g, x, ends
            finally:
                h.close()

        self.assertEqual(run([1, 3, 152]), run([152]))


if __name__ == "__main__":
    unittest.main()
