"""Tests for the paired trainer, run from a prepared Cantrip v125 directory."""

import copy
import tempfile
import unittest
from pathlib import Path

READY = (
    Path("teacher/0000.json.gz").is_file()
    and Path("upstream/ai/encoding.json").is_file()
)
if READY:
    import torch
    from jepa import JEPA, batches, features, model, restore, save, targets, transitions
    from jepa_arena import summarize
    from scale125 import batch, load, minibatches, objective, records
    from search import Host


@unittest.skipUnless(
    READY, "requires v125 upstream, vocabulary, v124.pt and teacher shard 0"
)
class Experiment(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.game = next(g for g in load(0) if not g["error"] and len(g["rows"]) > 10)
        cls.pairs = list(transitions(cls.game))
        cls.table = restore("v124.pt").table.numpy()

    def test_next_same_seat_across_turns(self):
        game = copy.deepcopy(self.game)
        game["rows"] = game["rows"][:5]
        for i, (r, actor) in enumerate(zip(game["rows"], (0, 1, 1, 0, 1))):
            r.update(actor=actor, turn=i + 1)
        for (record, goal), j in zip(
            reversed(list(transitions(game))), [3, 2, 4, None, None], strict=True
        ):
            self.assertEqual(
                goal, None if j is None else bytes.fromhex(game["rows"][j]["x"])
            )
        self.assertEqual(list(transitions(dict(game, error="invalid"))), [])
        game["rows"][-1]["visits"] = [1, 2]
        with self.assertRaisesRegex(ValueError, "search"):
            list(transitions(game))

    def test_same_order_and_labels_as_control(self):
        new = batches(self.pairs, 125, 16)
        original = minibatches(list(records(self.game)), 125, 16)
        for (b, _), ref in zip(new, original, strict=True):
            torch.testing.assert_close(b, ref, equal_nan=True, rtol=0, atol=0)

    @unittest.skipUnless(Path("actor").is_file(), "requires the v125 native actor")
    def test_native_teacher_replay(self):
        g = self.game
        host = Host("train.json", g["pair"], "115", "serve125")
        self.addCleanup(host.close)
        row = host.ask("start", g["seed"], 2)
        for i, saved in enumerate(g["rows"]):
            self.assertNotIn("truth", row)
            self.assertTrue(row["x"] == saved["x"], i)
            self.assertEqual(row["actor"], saved["actor"])
            self.assertEqual(row["base"], saved["base"])
            row = host.ask("finish" if i == 0 else "play", saved["base"])
        self.assertEqual(row["winner"], g["winner"])
        self.assertEqual(row["life"], g["end"]["life"])
        self.assertEqual(row["turn"], g["end"]["turn"])

    def test_markers_and_actions(self):
        items = self.pairs
        b = batch([r for r, _ in items], 128)
        x, ids, picks, other = targets(items, "cpu")
        self.assertEqual(len(ids), sum(goal is not None for _, goal in items))
        self.assertTrue(b[5][ids, picks].all() and b[5][ids, other].all())
        self.assertTrue((picks != other).all())
        torch.testing.assert_close(picks, b[6][ids].argmax(1))
        self.assertIsNone(targets([items[0]], "cpu"))
        # Alter only private labels. Nothing in the JEPA target should change.
        changed = copy.deepcopy(items)
        for (_, row, _), _ in changed:
            row["truth"] = []
        torch.testing.assert_close(x, targets(changed, "cpu")[0])

    def test_gradient_and_export(self):
        b, items = next(batches(self.pairs, 3, 16))
        net = model.build(
            model.Config(width=32, ffn=128, q_head=True), self.table, seed=125
        )
        j = JEPA(net, 0.9)
        base, tokens, summary = features(net, b)
        torch.testing.assert_close(base, objective(net, b)[0], rtol=0, atol=0)
        expected = net.body(*b[:5])
        torch.testing.assert_close((tokens, summary), expected)
        aux = j(tokens, summary, targets(items, "cpu"))
        aux.backward()
        self.assertGreater(net.norm.weight.grad.abs().sum(), 0)
        self.assertGreater(j.predict[0].weight.grad.abs().sum(), 0)
        self.assertTrue(
            all(not t.requires_grad and t.grad is None for t in j.target.parameters())
        )
        old = j.target.norm.weight.detach().clone()
        with torch.no_grad():
            net.norm.weight.add_(1)
        j.update(net)
        torch.testing.assert_close(j.target.norm.weight, old + 0.1)
        self.assertFalse(net.policy._forward_pre_hooks or net.value._forward_pre_hooks)
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "B.pt"
            save(net, path, 1, b[:6])
            served = restore(path)
            self.assertFalse(served.config.q_head)
            self.assertEqual(
                set(served.state_dict()),
                {k for k in net.state_dict() if not k.startswith("q.")},
            )

    def test_scoring_swaps_and_incomplete_pairs(self):
        def deal(left, right, error=None):
            return dict(
                games=[dict(winner=left, error=None), dict(winner=right, error=error)]
            )

        summary = summarize([deal(0, 1), deal(1, None), deal(0, None, "turn cap")])
        self.assertEqual(summary["complete"], 2)
        self.assertEqual(summary["B_wins"], 2)
        self.assertEqual(summary["A_wins"], 1)
        self.assertEqual(summary["draws"], 1)
        self.assertEqual(summary["B_score"], 0.625)


if __name__ == "__main__":
    unittest.main()
