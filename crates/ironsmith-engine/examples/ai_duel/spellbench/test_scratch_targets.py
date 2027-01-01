import unittest
import torch
from scratch_targets import target_features


class TargetTest(unittest.TestCase):
    def setUp(self):
        self.ids = torch.tensor([[[8,0,0,0],[2,11,0,0],[2,12,0,0],
                                  [6,11,1,0],[6,12,2,0],[7,17,0,0]]])
        self.x = torch.zeros(1,6,64)
        self.x[0,1,26] = self.x[0,2,27] = 1
        self.x[0,3:5,7] = 1
        self.x[0,5,4] = 1
        self.x[0,5,63] = 1/6

    def test_controller_and_history(self):
        src, features, valid = target_features(self.ids,self.x)
        self.assertEqual(src[valid].tolist(), [17,17])
        self.assertEqual(features[valid][:,:4].tolist(), [[1,0,0,0],[0,1,0,0]])

    def test_unknown_and_mixed(self):
        self.x[0,5,63] = 2/6
        self.assertFalse(target_features(self.ids,self.x)[2].any())
        self.ids[0,3:5,3] = 2
        self.assertEqual(target_features(self.ids,self.x)[0][0,3].item(),12)
        self.x[0,3,7] = 0
        self.x[0,3,0] = 1
        self.assertFalse(target_features(self.ids,self.x)[2].any())


class PriorityTest(unittest.TestCase):
    def test_only_pass_and_chosen_cast_can_change(self):
        from scratch_priority import apply_choice
        logits = torch.tensor([[0.,2.,3.],[3.,1.,2.],[1.,3.,0.],[2.,1.,3.]])
        passing = torch.tensor([[True,False,False]]).expand(4,3)
        spell = torch.tensor([[False,True,False]]).expand(4,3)
        score = torch.tensor([[0.,2.,0.],[0.,1.,0.],[0.,-1.,0.],[0.,-3.,0.]])
        out = apply_choice(logits,passing,spell,score)
        self.assertEqual(out.argmax(1).tolist(),[2,1,0,2])
        self.assertTrue(torch.equal(apply_choice(logits,passing,spell,score*0),logits))
