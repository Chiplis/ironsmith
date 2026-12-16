"""Counterfactual alignment, latent training, and production score guards."""

from copy import deepcopy
import os
from pathlib import Path
import unittest

if Path("v125-64.pt").exists():
    import torch
    import numpy as np
    from jepa_transformer import CardJEPA, ema, objective, text_table, model
    from jepa_card_player import adjust, model_path, CardPlayer


@unittest.skipUnless(Path("v125-64.pt").exists(), "requires prepared Cantrip archive")
class TransformerTests(unittest.TestCase):
    def test_root_prior_preserves_each_sign_and_the_terminals(self):
        scores = np.array([0.6, 0.605, 0.6, 0.59, 1, 0])
        states = [{}, {}, {}, {}, {"winner": 1}, {"winner": 0}]
        x = adjust(scores, states, [0.5, 0, 1, 1, 0, 1])
        np.testing.assert_array_equal(np.sign(x - x[0]), np.sign(scores - scores[0]))
        np.testing.assert_array_equal(x[-2:], scores[-2:])
        self.assertEqual(x[2], scores[2])
        self.assertLess(x[1], scores[1])
        self.assertGreater(x[3], scores[3])
        with self.assertRaises(ValueError):
            adjust(scores, states, [float("nan")] * 6)
        self.assertIs(adjust(scores, [states[4], *states[1:]], [0] * 6), scores)

    def test_reject_external_model_paths(self):
        for x in (".", "..", "../../v115", "/tmp/model.pt", ""):
            with self.assertRaises(ValueError):
                model_path(Path("root"), x)

    def test_action_changes_forecast_without_changing_visible_value(self):
        from jepa_transformer import SIZES

        self.assertEqual(set(SIZES), {"small", "medium", "large", "xl"})
        net = CardJEPA("small", text_table(), 17)
        self.assertTrue(1_000_000 < model.parameters(net) < 1_300_000)
        b, t = 3, 8
        k = torch.ones(b, t, dtype=torch.long)
        k[:, -2:] = 7
        nums = torch.zeros(b, t, 96)
        nums[:, -1, 0] = 1
        inputs = (
            k,
            torch.zeros_like(k),
            torch.zeros(b, t, 9, dtype=torch.long),
            torch.full((b, t, 4), 255, dtype=torch.long),
            nums,
            k == 7,
        )
        actions = torch.tensor([[7, 6], [6, 7], [7, 7]])
        h = torch.zeros(b, dtype=torch.long)
        out = net(inputs, actions, h)
        self.assertTrue(torch.equal(out["value"][0], out["value"][1]))
        self.assertTrue(torch.allclose(out["q"][0], out["q"][1].flip(0)))
        self.assertFalse(torch.allclose(out["future"][0, 0], out["future"][0, 1]))
        self.assertFalse(
            torch.allclose(out["future"], net(inputs, actions, h + 1)["future"])
        )
        target = net.target()
        goal = torch.randn_like(out["future"])
        info = dict(
            action=actions,
            win=torch.tensor([[1.0, 0.0], [0.0, 1.0], [1.0, 1.0]]),
            present=torch.tensor([[True, True], [True, False], [True, False]]),
        )
        loss = objective(out, info, goal)
        bad = goal.clone()
        bad[~info["present"]] = 123.0
        self.assertTrue(torch.allclose(loss, objective(out, info, bad)))
        with self.assertRaises(ValueError):
            objective(out, info, goal.requires_grad_())
        loss.backward()
        self.assertTrue(torch.isfinite(loss))
        self.assertGreater(net.dynamics[0].weight.grad.abs().sum().item(), 0)
        self.assertGreater(
            net.encoder.net.blocks[0].attention.qkv.weight.grad.abs().sum().item(), 0
        )
        self.assertTrue(
            all(p.grad is None and not p.requires_grad for p in target.parameters())
        )
        old = target.pool[0].weight.clone()
        with torch.no_grad():
            net.encoder.pool[0].weight.add_(1)
        ema(net.encoder, target, 0.75)
        self.assertTrue(torch.allclose(target.pool[0].weight, old + 0.25))

    @unittest.skipUnless(
        os.getenv("JEPA_TRAIN_PAIRS"), "requires generated training trajectories"
    )
    def test_collected_branches_share_root_and_do_not_cross_seats(self):
        from jepa_worlds import read
        from jepa_deltas import check_game, jobs
        from jepa_card_data import Pack, EXAMPLE
        from jepa_card_train import batch
        from jepa_card_player import visible

        data = read(Path(os.environ["JEPA_TRAIN_PAIRS"]) / "0000.json.gz")
        job = jobs(0)[0]
        pack = Pack()
        for g, seed in zip(data, job["seeds"], strict=True):
            check_game(g, job, seed)
            pack.game(g, job["fold"])
        records = np.array(pack.examples, dtype=EXAMPLE)
        pairs = records[records["action"] != records["base"]]
        self.assertGreater(len(pairs), 0)
        self.assertLess(len(pack.states), pack.counts["visits"])
        shard = dict(
            blob=np.frombuffer(b"".join(pack.states), np.uint8),
            offsets=np.cumsum([0] + list(map(len, pack.states))),
        )
        batch(shard, pairs, np.random.default_rng(17))
        for pair in pairs:
            for name in ("future", "reference"):
                for j in pair[name]:
                    if j >= 0:
                        self.assertEqual(pack.seats[j], pair["seat"])
        bad = deepcopy(data[0])
        branch = next(b for b in bad["branches"] if "winner" in b["end"])
        branch["rows"][0]["base"] = branch["other"]
        with self.assertRaises(ValueError):
            check_game(bad, job, bad["seed"])
        row = next(b["rows"][0] for b in data[0]["branches"] if "winner" in b["end"])
        with self.assertRaises(ValueError):
            visible([bytes.fromhex(row["x"])], 1 - row["actor"])
        with self.assertRaises(ValueError):
            CardPlayer.actions(None, dict(row, truth=[]), [row["base"]])


if __name__ == "__main__":
    unittest.main()
