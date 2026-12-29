import unittest

import torch

from duel_transformer import DuelTransformer, POLICY, SUMMARY, TOKENS, batches, encode, held_out


class TransformerTests(unittest.TestCase):
    def test_targets_never_enter_observation(self):
        row = dict(cards=[[1, "Creature", [0.] * 22]], turn=2, phase="main",
                   actions=[[[1, 0], [1.] * 48], [[0, 0], [0.] * 48]],
                   state=[0.] * 224, pick=0, hand_labels=[0]*5)
        first = encode(row, [], {}, {})
        row.update(pick=1, hand_labels=[1]*5)
        self.assertEqual(first, encode(row, [], {}, {}))
        self.assertEqual(first[0][1][1], 1)  # unseen card
        row["actions"] *= 32
        self.assertIsNone(encode(row, [], {}, {}))

    def test_whole_deals_and_no_lost_tail(self):
        lengths = torch.tensor([16, 15, 17, 22, 32, 33, 48, 49, 64])
        valid = held_out(torch.tensor([1, 1, 2, 5, 5, 6, 7, 8, 9]))
        self.assertEqual(valid.nonzero().flatten().tolist(), [3, 4])
        plans = batches(lengths, ~valid, 2, True, torch.Generator().manual_seed(42))
        self.assertEqual(sorted(i for indices, _ in plans for i in indices.tolist()),
                         [0, 1, 2, 5, 6, 7, 8])
        self.assertTrue(all(lengths[i].max() <= limit for i, limit in plans))

    @torch.no_grad()
    def test_padding_and_legality(self):
        net = DuelTransformer().eval()
        self.assertEqual(sum(p.numel() for p in net.parameters()), 4985607)
        ids = torch.zeros(2, TOKENS, 4, dtype=torch.long)
        ids[:, :4, 0] = torch.tensor([SUMMARY, 1, POLICY, POLICY])
        x = torch.randn(2, TOKENS, 48)
        state, phase = torch.randn(2, 225), torch.zeros(2, dtype=torch.long)
        logits, heads = net(ids, x, state, phase)
        self.assertEqual(tuple(heads.shape), (2, 6))
        self.assertTrue((logits.softmax(1)[ids[..., 0] != POLICY] == 0).all())
        trimmed, short = net(ids[:, :16], x[:, :16], state, phase)
        torch.testing.assert_close(logits[:, :16], trimmed)
        torch.testing.assert_close(heads, short)


if __name__ == "__main__":
    unittest.main()
