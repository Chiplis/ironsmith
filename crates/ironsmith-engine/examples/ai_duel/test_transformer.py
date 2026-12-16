import json
from pathlib import Path
import tempfile
import unittest

import torch
from train_transformer import Transformer, data, export, linear, pack, restore


class TransformerTest(unittest.TestCase):
    def test_full_width_attention_is_equivariant_and_masks_padding(self):
        torch.manual_seed(95)
        model = Transformer()
        g = [0.0] * 48
        t = torch.randn(96, 64).tolist()
        batch = pack([(g, t[:3]), (g, t)])
        # Make unused entries nonzero to test the mask independently of padding.
        batch[1][0, 3:] = 70.0
        pred = model(*batch)
        torch.testing.assert_close(pred[0], model(*pack([(g, t[:3])]))[0])
        torch.testing.assert_close(pred[1], model(*pack([(g, t[::-1])]))[0])
        self.assertEqual(len(linear(model)), 11)
        torch.testing.assert_close(pred, restore(Transformer(), export(model))(*batch))
        pred.sum().backward()
        for block in model.blocks:
            gradients = block.qkv.weight.grad.view(3, 4, 8, 32)
            self.assertTrue((gradients.abs().sum((2, 3)) > 0).all())

    def test_split_guards_and_game_weighting(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            decks = [dict(split="train", main={str(k): 60}) for k in range(6)]
            deck_token = [0.0] * 64
            deck_token[15] = 1.0
            row = [1, 0, [[0.0] * 48, [deck_token, deck_token]]]
            for i in range(3):
                record = dict(
                    pair=[2 * i, 2 * i + 1],
                    seat=2,
                    seed=i,
                    winner=0,
                    positions=[row] * (i + 1),
                    error=None,
                )
                (root / f"{i}.jsonl").write_text(json.dumps(record))
            parts = data(root, decks, [1], [2])
            self.assertEqual([sum(s[2] for s in part) for part in parts], [1.0] * 3)
            with self.assertRaises(ValueError):
                data(root, decks, [1], [1, 2])
            decks[4]["split"] = "test"
            with self.assertRaises(ValueError):
                data(root, decks, [1], [2])
            decks[4] = decks[0]
            with self.assertRaises(ValueError):
                data(root, decks, [1], [2])
