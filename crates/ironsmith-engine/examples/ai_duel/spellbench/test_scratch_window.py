import unittest
import torch
from scratch_window import windows,Window
from scratch_effect import ContextTactical


class WindowTest(unittest.TestCase):
    def test_public_side_and_padding(self):
        ids=torch.zeros(2,8,4,dtype=torch.long)
        ids[:,1,0]=3
        x=torch.zeros(2,8,64)
        x[0,1,26]=x[1,1,27]=1
        x[1,7,26]=1
        f=windows(ids,x)
        self.assertEqual(f[:,2].tolist(),[1,0])
        self.assertEqual(f[:,10].tolist(),[0,1])
        self.assertTrue(torch.equal(f,windows(ids[:,:2],x[:,:2])))

    def test_only_spell_score_changes(self):
        from scratch_effect import features
        ids=torch.zeros(1,8,4,dtype=torch.long)
        ids[0,:4,0]=torch.tensor([8,1,6,6])
        ids[0,1,1]=ids[0,3,1]=5
        ids[0,3,2]=1
        x=torch.zeros(1,8,64)
        x[0,2,0]=x[0,3,4]=1
        phase=torch.tensor([3])
        width=features(ids,x)[0].shape[1]
        model=Window(width).eval()
        old=ContextTactical(width).eval()
        old.load_state_dict({k:v for k,v in model.state_dict().items() if k!='window.weight'})
        y,v=model(ids,x,phase)
        y0,v0=old(ids,x,phase)
        self.assertTrue(torch.equal(y,y0) and torch.equal(v,v0))
        y[0,3].backward()
        self.assertEqual(model.window.weight.grad[5,1].item(),1.)
        with torch.no_grad():
            model.window.weight[5,1]=2.
        y1,v1=model(ids,x,phase)
        self.assertTrue(torch.equal(v,v1))
        self.assertTrue(torch.equal(y[:,2],y1[:,2]))
        self.assertAlmostEqual((y1-y)[0,3].item(),2.,places=5)


class DeckTest(unittest.TestCase):
    def test_shared_cards_and_private_input(self):
        from scratch_decks import evidence
        lookup=torch.zeros(256,8)
        lookup[5,0:2]=1
        lookup[6,1]=1
        lookup[7,2]=1
        ids=torch.tensor([[[1,5,0,0],[2,6,0,0],[2,7,0,0]]])
        x=torch.zeros(1,3,64)
        x[0,1:,27]=1
        self.assertEqual(evidence(ids,x,lookup)[0,:3].tolist(),[0.5,0.5,0.])
        x[0,1,27]=0
        x[0,1,26]=1
        self.assertEqual(evidence(ids,x,lookup)[0,:3].tolist(),[0.,1.,0.])
        ids[0,2,1]=5
        self.assertEqual(evidence(ids,x,lookup)[0,:3].tolist(),[0.,1.,0.])
