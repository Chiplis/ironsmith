"""Run in the prepared v125 directory. No data is generated on disk outside a temporary directory."""

import copy
import gzip
import json
import random
from collections import Counter
import tempfile
import unittest
from unittest.mock import patch
from pathlib import Path

READY = Path("v125-64.pt").is_file() and Path("teacher/0000.json.gz").is_file()
if READY:
    import torch
    import numpy as np
    from jepa_features import (
        BASE,
        restore,
        make_shard,
        encode,
        unpack,
        digest,
        vocabulary_hash,
    )
    from jepa_policy import Planner, Policy, objective, LATENT, STATE, OPTION
    from jepa_critic import Critic
    from jepa_effects import Dynamics
    from jepa_branches import continuation
    from jepa_league import panel, verify
    from jepa_lookahead import candidates, compare, play
    from jepa_report import paired
    from jepa_audit import readout
    from search import Inference


@unittest.skipUnless(READY, "requires the v125 run directory")
class V125(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        with gzip.open("teacher/0000.json.gz") as f:
            cls.games = json.load(f)
        cls.base = restore(BASE)
        cls.rows = [
            {k: v for k, v in r.items() if k != "truth"}
            for r in cls.games[0]["rows"][:12]
        ]

    def test_time_links_are_same_game_and_actor(self):
        games = [
            (dict(g, rows=g["rows"][:40]), i == 1) for i, g in enumerate(self.games[:2])
        ]
        data = make_shard(self.base, games)
        meta = data["meta"]
        for i, (pick, nxt, turn, seed, seat, valid, t) in enumerate(meta):
            self.assertTrue(0 <= pick < data["count"][i])
            same = [
                j
                for j in range(i + 1, len(meta))
                if tuple(meta[j, 3:6]) == (seed, seat, valid)
            ]
            self.assertEqual(nxt, next(iter(same), -1))
            self.assertEqual(turn, next((j for j in same if meta[j, 6] > t), -1))

    def test_no_hidden_labels_or_next_action_as_features(self):
        g = dict(self.games[0], rows=self.games[0]["rows"][:14])
        fake = copy.deepcopy(g)
        fake["winner"] = 1
        for r in fake["rows"]:
            r["truth"] = [[0, True]]
            r["base"] = (r["base"] + 1) % bytes.fromhex(r["x"])[4]
        a = make_shard(self.base, [(g, False)])
        b = make_shard(self.base, [(fake, False)])
        for k in a:
            if k != "meta":
                np.testing.assert_array_equal(a[k], b[k])
        self.assertTrue((a["meta"][:, 0] != b["meta"][:, 0]).all())
        fake["rows"][1]["visits"] = [1, 1]
        with self.assertRaises(ValueError):
            make_shard(self.base, [(fake, False)])

    def test_equivariance_and_training_signal(self):
        torch.manual_seed(11)
        model = Planner()
        x = (
            torch.randn(5, STATE),
            torch.randn(5, 3, OPTION),
            torch.randn(5, 3, 64),
            torch.randn(5, 3),
        )
        logits, eff, goal = model(*x)
        swap = model(x[0], *(v.flip(1) for v in x[1:]))
        torch.testing.assert_close((logits.flip(1), eff.flip(1), goal), swap)
        y = torch.tensor([0, 1, 2, 0, 2])
        target = torch.nn.functional.normalize(torch.randn(5, 2, LATENT), dim=-1)
        mask = torch.tensor([[True, False]] * 5)

        def loss(t, w):
            return objective((logits, eff, goal), y, t, mask, y == 0, w)

        altered = target.clone()
        altered[:, 1] = -target[:, 1]
        torch.testing.assert_close(loss(target, 1), loss(altered, 1))
        torch.testing.assert_close(loss(target, 0), loss(-target, 0))
        self.assertNotEqual(loss(target, 1).item(), loss(-target, 1).item())
        loss(target, 1).backward()
        self.assertGreater(model.effect.weight.grad.norm().item(), 0)
        self.assertGreater(model.goal[-1].weight.grad.norm().item(), 0)

    def test_policy_and_search_compatible(self):
        with tempfile.TemporaryDirectory() as tmp:
            plan = Path(tmp) / "test.jepa"
            torch.save(
                dict(
                    net=Planner().state_dict(),
                    base=digest(BASE),
                    vocab=vocabulary_hash(),
                ),
                plan,
            )
            baseline = Inference(BASE)(self.rows)
            player = Policy(str(plan) + "@0")
            pred = player(self.rows)
            for (v, p, w), (v0, p0, w0) in zip(pred, baseline, strict=True):
                self.assertAlmostEqual(v, v0, places=4)
                np.testing.assert_allclose(p, p0, atol=1e-5)
                self.assertEqual(w.keys(), w0.keys())
                for name in w:
                    self.assertAlmostEqual(w[name], w0[name], places=4)
            with self.assertRaises(ValueError):
                player([self.games[0]["rows"][0]])
            # A damaged legal mask must never silently remap an action.
            raw = bytearray.fromhex(self.rows[0]["x"])
            raw[6] &= 254
            with self.assertRaises(ValueError):
                player([dict(x=raw.hex())])
            ck = Path(tmp) / "critic"
            net = Critic()
            torch.save(dict(net=net.state_dict(), base=digest(BASE)), ck)
            effect = Path(tmp) / "effect"
            torch.save(
                dict(
                    model=Dynamics().state_dict(),
                    weight=net.head[-1].weight.detach(),
                    net=digest(BASE),
                    critic=digest(ck),
                ),
                effect,
            )
            active = Policy(f"{plan}@1@0@{effect}@{ck}@6")
            for r, (v, p, w) in zip(self.rows, active(self.rows), strict=True):
                self.assertLessEqual(abs(v), 1)
                self.assertAlmostEqual(sum(p), 1, places=5)
                self.assertEqual(len(p), bytes.fromhex(r["x"])[4])

    def test_different_perspective_excluded(self):
        class Script:
            def __init__(self):
                self.ops = []

            def ask(self, *args):
                self.ops.append(args)
                return [
                    dict(actor=1, turn=6, base=1, node=12, x="opponent"),
                    dict(actor=0, turn=6, life=[4, 7], x="mine"),
                ][len(self.ops) - 1]

        h = Script()
        end = continuation(h, dict(node=10), 0, 0, 5)
        self.assertEqual(h.ops, [("branch", 0, 10), ("branch", 1, 12)])
        self.assertEqual(end["x"], "mine")
        self.assertIsNone(continuation(Script(), dict(node=10), 0, 0, 5, 1))

    def test_compact_ignores_encoder_and_prior(self):
        # The stored training tensors include the target network's features.
        # Compare against what the direct-only runtime can compute on its own.
        d = unpack([bytes.fromhex(r["x"]) for r in self.rows])
        full = encode(self.base, d)
        small = encode(None, d)
        for key in ("state", "option"):
            np.testing.assert_array_equal(
                full[key][:, -small[key].shape[1] :], small[key]
            )
        m = Planner(width=64, compact=True)
        with tempfile.TemporaryDirectory() as tmp:
            file = Path(tmp) / "compact.jepa"
            torch.save(
                dict(
                    net=m.state_dict(),
                    vocab=vocabulary_hash(),
                    compact=True,
                    table=self.base.table,
                ),
                file,
            )
            p = Policy(str(file))
            self.assertIsNone(p.base)
            offset = 0
            for i, (v, prob, belief) in enumerate(p(self.rows)):
                size = full["count"][i]
                block = slice(offset, offset + size)
                expected = m(
                    torch.tensor(full["state"][i : i + 1]),
                    torch.tensor(full["option"][None, block]),
                    self.base.table[full["card"][None, block]],
                    torch.tensor(full["prior"][None, block]),
                )[0]
                np.testing.assert_allclose(
                    prob, expected.detach().softmax(1)[0].numpy(), atol=1e-6
                )
                self.assertIsNone(v)
                self.assertIsNone(belief)
                offset += size

    def test_heldout_panels(self):
        self.assertEqual(len(panel("test", 128000000, 58)), 58)
        for f, _, _, _ in panel("dev", 127900000, 24):
            self.assertEqual(f, "train.json")
        from evaluate import key, decks

        seen = {key(d) for d in decks("train.json") if d["split"] == "train"}
        for file, pair, _, _ in panel("test", 128000000, 58):
            seen.update(key(decks(file)[i]) for i in pair)
        for file, pair, fmt, _ in panel("unused", 129500000, 59):
            for i in pair:
                deck = decks(file)[i]
                self.assertEqual(deck["format"], fmt)
                self.assertEqual(deck["split"], "test")
                self.assertNotIn(key(deck), seen)
                seen.add(key(deck))

    def test_verify_pair(self):
        file, pair, fmt, seed = match = panel("test", 128000000, 1)[0]
        games = [
            dict(
                candidate_seat=i,
                seat=2,
                seed=seed,
                winner=i,
                error=None,
                end=dict(winner=i),
            )
            for i in range(2)
        ]
        deal = dict(file=file, pair=pair, format=fmt, seed=seed, games=games)
        verify(deal, match)
        for invalid in (
            dict(candidate_seat=0),
            dict(seed=seed + 1),
            dict(winner=0),
            dict(seat=0),
        ):
            with self.assertRaises(ValueError):
                verify(dict(deal, games=[games[0], dict(games[1], **invalid)]), match)
        with self.assertRaises(ValueError):
            verify(dict(deal, games=games[:1]), match)

    def test_native_rival_seats_and_prompt_accounting(self):
        file, pair, fmt, seed = match = panel("unused", 129500000, 1)[0]
        games = []
        for seat in (0, 1):
            stats = [{"prompts": 4}, {"prompts": 6}]
            stats[seat]["changed"] = 2
            games.append(
                dict(
                    candidate_seat=seat,
                    seat=seat,
                    seed=seed,
                    winner=0,
                    end=dict(winner=0),
                    error=None,
                    stats=stats,
                )
            )
        deal = dict(file=file, pair=pair, format=fmt, seed=seed, games=games)
        verify(deal, match, native_rival=True)
        with self.assertRaises(ValueError):
            verify(deal, match)
        games[0]["seat"] = 2
        with self.assertRaises(ValueError):
            verify(deal, match, native_rival=True)
        games[0]["seat"] = 0
        games[1]["stats"][0]["changed"] = 1
        with self.assertRaises(ValueError):
            verify(deal, match, native_rival=True)

    def test_paired_statistics_keep_matchups_together(self):
        first = np.array([1.0, 0.0, np.nan])
        second = np.array([0.0, 1.0, 0.0])
        self.assertEqual(
            paired(first, second), dict(matchups=2, mean=0.5, interval95=[0.5, 0.5])
        )
        self.assertEqual(paired(first, first, True)["interval95"], [0.0, 0.0])
        with self.assertRaises(ValueError):
            paired(first, second[:2])

    def test_readout_respects_game_boundaries(self):
        x = torch.ones(12, 2)
        y = torch.ones(12, 2)
        deals = torch.arange(6).repeat_interleave(2)
        before = readout(x, y, deals)
        y[1] = -500
        after = readout(x, y, deals)
        self.assertEqual(before[0], after[0])
        self.assertLess(after[2], 0)

    def test_rival_only_search(self):
        class Script:
            def __init__(self):
                self.ops = []

            def ask(self, *command):
                self.ops.append(command)
                if len(self.ops) > 3:
                    return dict(winner=0)
                return dict(actor=(len(self.ops) - 1) % 2, turn=3, ask="May", base=0)

        def player(rows):
            return [(0.0, np.array([0.6, 0.4]), {})]

        h = Script()
        with patch("jepa_lookahead.search", return_value=([1, 3], [0, 0])) as search:
            g = play(h, [player, player], 111, 1, puct_seat=1)
        self.assertEqual(search.call_count, 1)
        self.assertEqual(
            h.ops, [("start", 111, 2), ("play", 0), ("finish", 1), ("play", 0)]
        )
        self.assertNotIn("attempts", g["stats"][0])
        self.assertEqual(g["stats"][1]["overrides"], 1)

    def test_lookahead_charges_both_lines_and_checks_perspective(self):
        class Host:
            def __init__(self):
                self.root = dict(actor=1, node=8, x="same")
                self.calls = []

            def ask(self, op, pick, node):
                if op == "world":
                    return self.root
                self.calls.append((op, pick, node))
                return dict(winner=pick, turn=4, life=[0, 2])

        h = Host()
        row = dict(turn=3, actor=1, ask="May", x="same")
        pred = (None, np.array([0.6, 0.4]), {})
        options = candidates(row, pred[1])
        self.assertEqual(options, [0, 1])
        self.assertIsNone(candidates(row, np.array([0.99, 0.01])))
        stats = Counter()

        def evaluate(budget):
            return compare(h, None, row, pred, options, random.Random(0), stats, budget)

        self.assertIsNone(evaluate(1))
        self.assertEqual(evaluate(2), 1)
        self.assertEqual(h.calls, [("branch", 0, 8), ("branch", 1, 8)])
        self.assertEqual(stats["steps"], 2)
        self.assertEqual(stats["overrides"], 1)
        h.root["actor"] = 0
        with self.assertRaises(ValueError):
            evaluate(2)


if __name__ == "__main__":
    unittest.main()
