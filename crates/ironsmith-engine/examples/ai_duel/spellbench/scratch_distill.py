"""Fit the expected combat action difference from paired self-play search worlds."""
from pathlib import Path
import os,json,gzip,sys
import numpy as np
import torch
from torch import nn
from scratch import read,actor,atomic,digest,encode,pack
from scratch_wide import Wide
from scratch_pairs import fingerprint
from scratch_effect import features
from scratch_formation import race


def design(ids,x):
    basic,yes,block=features(ids,x)
    race_data,_=race(ids,x)
    zone,name,obj,other=ids.unbind(-1)
    field=(zone==2)&(x[:,:,35]>0)
    ready=(x[:,:,34]==0)
    own=field&(x[:,:,26]>0)
    foe=field&(x[:,:,27]>0)
    prior=x[:,:,59]>0
    attacking=x[:,:,60]>0
    index=torch.arange(x.size(1))[None,:]
    selected=(obj*yes.long()).sum(1,keepdim=True)
    target=(other*yes.long()).sum(1,keepdim=True)
    a=index==selected
    b=(index==target)&(target>0)
    power=x[:,:,42]
    def metrics(mask):
        return torch.stack([mask.sum(1)/3,(mask*power).sum(1),
                            (mask*x[:,:,43]).sum(1),(mask*power).amax(1)],1)
    more=[metrics(mask) for mask in
        [own&prior,foe&attacking,own&ready&~prior&~a,foe&attacking&~b,
         foe&~ready,own&~ready,own&(other==target)&(other>0)]]
    extra=torch.cat([(x[:,:,42:59]*mask[:,:,None]).sum(1) for mask in (a,b)],1)
    return torch.cat([basic,race_data,extra,*more],1),yes,block


class Score(nn.Module):
    def __init__(self,n):
        super().__init__()
        self.register_buffer('mean',torch.zeros(n))
        self.register_buffer('scale',torch.ones(n))
        self.mlp=nn.Sequential(nn.Linear(n,64),nn.SiLU(),nn.Linear(64,24),nn.SiLU(),nn.Linear(24,2))

    def forward(self,x,b):
        y=self.mlp(((x-self.mean)/self.scale).clamp(-5,5))
        return y.gather(1,b.long()).flatten()


class Distilled(Wide):
    def __init__(self,width,n,margin):
        super().__init__(width)
        self.comparison=Score(n)
        self.margin=margin

    def forward(self,ids,x,phase):
        y,v=super().forward(ids,x,phase)
        active=((ids[:,:,0]==6)&((x[:,:,15]+x[:,:,17])>0)).any(1)
        if active.any():
            z=ids[active]
            a=x[active]
            f,yes,block=design(z,a)
            diff=self.comparison(f,block)
            contested=((z[:,:,0]==2)&(a[:,:,27]>0)&(a[:,:,35]>0)&(a[:,:,34]==0)).any(1)
            use=(block[:,0]|contested)&(diff.abs()>self.margin)
            y[active]=torch.where(use[:,None]&(z[:,:,0]==6),yes.float()*diff[:,None],y[active])
        return y,v


def dataset(folder,cards,rounds):
    X=[]; B=[]; Y=[]; old=[]; hold=[]; errors=0
    for i in range(rounds):
        with gzip.open(folder/f'{i:04}.json.gz') as f:
            g=json.load(f)
        errors+=g['stats']['errors']
        assert all(z['roles']==['live','live'] for z in g['games'])
        for offset in range(0,len(g['records']),128):
            part=g['records'][offset:offset+128]
            rows=[]
            for r in part:
                row=encode(r['obs'],r['hist'],cards)
                assert fingerprint(row)==r['signature']
                assert r['choices'] in ([1,0],[0,1]) and row[4]==2
                rows.append(row)
                old.append(r['choices'][0])
                Y.append(np.mean(r['margins'])*(1-2*r['choices'][0]))
                hold.append(1 if i%5==0 else (2 if i%5==2 else 0))
            ids,x,_=pack(rows,'cpu')
            f,yes,block=design(ids,x)
            assert (yes.sum(1)==1).all()
            X.append(f)
            B.append(block)
    return torch.cat(X),torch.cat(B),torch.tensor(Y,dtype=torch.float32),torch.tensor(old),torch.tensor(hold),errors


def train(source,folder,dest,rounds):
    torch.set_num_threads(1)
    torch.manual_seed(48713)
    path=source/'375000.pt'
    cfg=json.loads((folder/'config.json').read_text())
    assert cfg['source']=='learner self-play only' and cfg['model']==digest(path)
    ck=read(path)
    X,b,y,old,held,errors=dataset(folder,ck['state']['cards'],rounds)
    test=held==2
    tr=torch.where(held==0)[0]
    held=held==1
    model=Score(X.shape[1])
    model.mean.copy_(X[tr].mean(0))
    model.scale.copy_(X[tr].std(0).clamp(min=0.08))
    opt=torch.optim.AdamW(model.parameters(),lr=0.001,weight_decay=0.02)
    margin=0.04
    history=[]
    for epoch in range(20):
        for ix in tr[torch.randperm(len(tr))].split(256):
            pred=model(X[ix],b[ix])
            loss=(pred-y[ix]).square().mean()
            opt.zero_grad()
            loss.backward()
            opt.step()
        with torch.no_grad():
            pred=model(X[held],b[held])
            truth=y[held]
            change=torch.where(pred.abs()>margin,(pred>0).long(),old[held])-old[held]
            benefit=change*truth
            history.append(dict(mse=float((pred-truth).square().mean()),
                changes=int((change!=0).sum()),mean_delta=float(benefit.mean()),
                gains=int((benefit>0).sum()),losses=int((benefit<0).sum())))
            if epoch==0 or history[-1]['mse'] < history[best]['mse']:
                best=epoch
                weights={k:v.clone() for k,v in model.state_dict().items()}
    model.load_state_dict(weights)
    with torch.no_grad():
        pred=model(X[test],b[test])
        truth=y[test]
        delta=(torch.where(pred.abs()>margin,(pred>0).long(),old[test])-old[test])*truth
        metrics=dict(rows=len(pred),mean_delta=float(delta.mean()),mse=float((pred-truth).square().mean()),
                     gains=int((delta>0).sum()),losses=int((delta<0).sum())) if len(pred) else None
    stats=dict(selected_epoch=best+1,independent=metrics,model=cfg['model'],width=X.shape[1],margin=margin,rounds=rounds,
               errors=errors,train=len(tr),validation=int(held.sum()),history=history)
    print(stats,flush=True)
    net=Distilled(ck['state']['joint_width'],X.shape[1],margin)
    diff=net.load_state_dict(ck['model'],strict=False)
    assert not diff.unexpected_keys and all(k.startswith('comparison.') for k in diff.missing_keys)
    net.comparison.load_state_dict(model.state_dict())
    ck['distilled']=stats
    ck['model']=net.state_dict()
    ck.pop('optimizer')
    dest.mkdir(exist_ok=False)
    for name in ['actor','pool.json','pilot.json','0.pt','validation.jsonl.gz','375000.pt']:
        os.link(source/name,dest/name)
    atomic(dest/'config.json',stats)
    atomic(dest/'effect.pt',ck)
    os.link(dest/'effect.pt',dest/'latest.pt')
    actor(dest/'effect.pt')


if __name__=='__main__':
    train(*map(Path,sys.argv[1:4]),int(sys.argv[4]))
