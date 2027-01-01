"""Marginalize over independent future hands, conditional on compatible own lists."""
import argparse,json,os
from pathlib import Path
import numpy as np
import torch
from torch import nn
from torch.nn import functional as F
from scratch import actor,read,digest,atomic
from scratch_london import decks
from scratch_wide import Wide


class HandValue(nn.Module):
    def __init__(self):
        super().__init__()
        self.cards=nn.Embedding(256,48,padding_idx=0)
        self.mlp=nn.Sequential(nn.Linear(52,64),nn.SiLU(),nn.Linear(64,32),nn.SiLU(),nn.Linear(32,1))

    def forward(self,hand,d):
        count=self.cards(hand).sum(1)/3
        return self.mlp(torch.cat([count,F.one_hot(d,4).float()],1)).flatten()


class Redraw(Wide):
    def __init__(self,width):
        super().__init__(width)
        self.estimate=HandValue()
        self.register_buffer('eligible',torch.zeros(256,8))
        self.register_buffer('future_hand',torch.zeros(3,8))

    def forward(self,ids,x,phase):
        y,v=super().forward(ids,x,phase)
        zone,name=ids[:,:,0],ids[:,:,1]
        hist=zone==7
        depth=hist.sum(1)
        hand=zone==1
        initial=(depth<3)&(hand.sum(1)==7)&(~(hist&(x[:,:,12]==0)).any(1))
        initial=initial&((zone==6)&(x[:,:,12]>0)).any(1)
        if initial.any():
            rows=torch.where(initial)[0]
            cards=name[rows][hand[rows]].reshape(-1,7)
            d=depth[rows]
            keep=self.estimate(cards,d).sigmoid()
            match=self.eligible[cards].prod(1)
            count=match.sum(1)
            future=(self.future_hand[d]*match).sum(1)/count.clamp(min=1)
            delta=keep-future
            active=(count>0)&(delta.abs()>0.01)
            y[rows]=torch.where(active[:,None]&(zone[rows]==6),x[rows,:,13]*delta[:,None],y[rows])
        return y,v


def build(root,data,dest):
    torch.manual_seed(76432)
    rng=np.random.default_rng(76432)
    path=root/'wide400/375000.pt'
    ck=read(path)
    vocab=ck['state']['cards']
    pools=torch.tensor([[vocab[k] for k in deck] for deck in decks(root/'wide400')])
    raw=np.load(data/'hands.npy')
    # All branches and both seats of a deal stay in the same partition.
    test=(raw[:,0]//2)%11==0
    tr=np.flatnonzero(~test)
    hands=torch.from_numpy(raw[:,6:].astype(np.int64))
    depth=torch.from_numpy(raw[:,3].astype(np.int64))
    y=torch.from_numpy(raw[:,5].astype(np.float32))
    model=HandValue()
    opt=torch.optim.AdamW(model.parameters(),lr=0.002)
    history=[]
    for epoch in range(12):
        rng.shuffle(tr)
        for i in range(0,len(tr),1024):
            batch=tr[i:i+1024]
            pred=model(hands[batch],depth[batch])
            loss=F.binary_cross_entropy_with_logits(pred,y[batch])
            opt.zero_grad()
            loss.backward()
            opt.step()
        with torch.no_grad():
            pred=model(hands[test],depth[test])
            history.append([float(F.binary_cross_entropy_with_logits(pred,y[test])),
                            float(((pred>0)==(y[test]>0)).float().mean())])
        print(epoch,history[-1],flush=True)
    net=Redraw(ck['state']['joint_width'])
    diff=net.load_state_dict(ck['model'],strict=False)
    assert not diff.unexpected_keys and all(k.startswith(('estimate.','eligible','future_hand')) for k in diff.missing_keys)
    net.estimate.load_state_dict(model.state_dict())
    with torch.no_grad():
        for j,pool in enumerate(pools):
            net.eligible[pool,j]=1.
            idx=torch.rand(16384,len(pool)).topk(7).indices
            deals=pool[idx]
            continuation=None
            for d in [3,2,1]:
                value=model(deals,torch.full((len(deals),),d)).sigmoid()
                if continuation is not None:
                    value=torch.maximum(value,continuation)
                continuation=value.mean()
                net.future_hand[d-1,j]=continuation
    cfg=dict(parent=digest(path),source=digest(data/'hands.npy'),train=len(tr),held=int(test.sum()),
             history=history,seed=76432,samples=16384,continuation=net.future_hand.tolist())
    ck['redraw_fit']=cfg
    ck['model']=net.state_dict()
    ck.pop('optimizer')
    dest.mkdir(exist_ok=False)
    for name in ['actor','pool.json','pilot.json','validation.jsonl.gz','0.pt','375000.pt']:
        os.link(path.parent/name,dest/name)
    atomic(dest/'config.json',cfg)
    atomic(dest/'effect.pt',ck)
    os.link(dest/'effect.pt',dest/'latest.pt')
    actor(dest/'effect.pt')


if __name__=='__main__':
    import sys
    torch.set_num_threads(1)
    build(*map(Path,sys.argv[1:]))
