import unittest
import numpy as np
import torch
from scratch_auxiliary import Auxiliary,labels,forward_loss
from scratch_exchange import Exchange
from scratch import pack
from scratch_effect import features


def example(turn,card):
    ids=np.zeros((6,4),np.int64)
    ids[:,0]=[8,1,2,2,6,6]
    ids[1,1]=card
    ids[5,2]=2
    x=np.zeros((6,64),np.float32)
    x[0,1]=turn/40
    x[0,2:4]=1,1/7
    x[0,12:14]=0.5,1/7
    x[2,26]=x[3,27]=x[2,35]=x[3,35]=1
    x[4,16]=x[5,15]=1
    return ids,x,0,4,2


class Trial(unittest.TestCase):
    def test_label_isolation(self):
        game=dict(seed=9,error=None,end=[6,[7,-1]],roles=['live','live'])
        a,b,c=example(3,2),example(4,3),example(5,4)
        def collect():
            return labels([game],{9:[(s,0,(r,4,0.,0.)) for s,r in [(0,a),(1,b),(0,c)]]})
        supervision=collect()
        t,m=supervision[id(a)]
        self.assertEqual(t[13],1)
        self.assertEqual(t[9],0)
        self.assertEqual(supervision[id(b)][0][8],1)
        self.assertEqual(supervision[id(c)][0][9],1)
        batch=pack([a],'cpu')
        width=features(*batch[:2])[0].shape[1]
        model=Auxiliary(width)
        y,v,loss=forward_loss(model,batch,[a],supervision,'cpu')
        b[0][1,1]=28
        z,u,newloss=forward_loss(model,batch,[a],collect(),'cpu')
        self.assertTrue(torch.equal(y,z) and torch.equal(v,u))
        self.assertNotEqual(float(loss.detach()),float(newloss.detach()))
        loss.backward()
        self.assertGreater(float(model.name.weight.grad.norm()),0)
        game['roles']=['live','effect']
        self.assertEqual(collect()[id(a)][1][10],0)
        game['error']='limit'
        self.assertFalse(collect())

    def test_combat_adjustment(self):
        row=example(1,7)
        ids,x,_=pack([row],'cpu')
        net=Exchange()
        y=net(ids,x)
        self.assertEqual(float(y.detach().abs().max()),0)
        y.sum().backward()
        self.assertGreater(float(net.joint[-1].weight.grad.norm()),0)
        with torch.no_grad():
            net.joint[-1].bias.fill_(50)
        self.assertEqual(int(net(ids,x).nonzero().size(0)),1)
        self.assertLessEqual(float(net(ids,x).detach().abs().max()),3)
